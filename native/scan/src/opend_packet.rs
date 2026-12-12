//! Encode one outbound packet using the SDK connection's negotiated format and session.
use nas_market_opend::{packet_cipher, packet_frame};
use pyo3::{
    exceptions::{PyException, PyValueError},
    prelude::*,
    types::{PyByteArray, PyBytes, PyDict, PyString},
};

type Object<'py> = Bound<'py, PyAny>;
type Reply<'py> = (i32, Object<'py>, Object<'py>, u32, u32);

pub(super) fn session_cipher<'py>(
    manager: &Object<'py>,
    conn_id: &Object<'py>,
    method: &Object<'py>,
    data: &[u8],
    decrypt: bool,
) -> PyResult<Option<Vec<u8>>> {
    // A custom SDK adapter can implement its own transport encryption callback.
    if method
        .getattr("__module__")
        .and_then(|x| x.extract::<String>())
        .ok()
        .as_deref()
        != Some("moomoo.common.conn_mng")
        || method
            .getattr("__qualname__")
            .and_then(|n| n.extract::<String>())
            .ok()
            .as_deref()
            != Some(if decrypt {
                "FutuConnMng.decrypt_conn_data"
            } else {
                "FutuConnMng.encrypt_conn_data"
            })
    {
        return Ok(None);
    }
    let session = manager.call_method1("get_conn_info", (conn_id,))?;
    let Ok(info) = session.downcast::<PyDict>() else {
        return Ok(None);
    };
    let Some(key) = info.get_item("conn_key")? else {
        return Ok(None);
    };
    let Ok(key) = key.downcast::<PyString>() else {
        return Ok(None);
    };
    let iv = info.get_item("conn_iv")?.filter(|x| !x.is_none());
    let iv = match &iv {
        None => {
            if let Some(cached) = info.get_item("aes_cryptor")? {
                let module: String = cached.get_type().getattr("__module__")?.extract()?;
                if !matches!(
                    module.as_str(),
                    "Cryptodome.Cipher._mode_ecb" | "Crypto.Cipher._mode_ecb"
                ) {
                    return Ok(None);
                }
            }
            None
        }
        Some(iv) => match iv.downcast::<PyString>() {
            Ok(iv) => Some(iv.to_cow()?),
            Err(_) => return Ok(None),
        },
    };
    let crypt = if decrypt {
        packet_cipher::decrypt
    } else {
        packet_cipher::encrypt
    };
    Ok(crypt(
        data,
        key.to_cow()?.as_bytes(),
        iv.as_deref().map(str::as_bytes),
    ))
}

#[pyfunction]
pub fn opend_pack_quote<'py>(
    py: Python<'py>,
    body: &Bound<'py, PyBytes>,
    request_type: &Object<'py>,
    protocol: u32,
    conn_id: &Object<'py>,
    serial: u32,
    utils: &Object<'py>,
) -> PyResult<Reply<'py>> {
    let config = utils.getattr("SysConfig")?;
    let format: i32 = config.call_method0("get_proto_fmt")?.extract()?;
    let serial = if serial == 0 {
        utils.call_method0("get_unique_id32")?.extract()?
    } else {
        serial
    };
    let manager = utils.getattr("FutuConnMng")?;
    let encrypted = manager
        .call_method1("is_conn_encrypt", (conn_id,))?
        .is_truthy()?;
    let (plain, mut size) = match format {
        0 => (body.clone(), body.as_bytes().len()),
        1 => {
            let request = request_type.call_method1("FromString", (body,))?;
            let json = utils.call_method1("MessageToJson", (request,))?;
            (
                json.call_method0("encode")?.downcast_into::<PyBytes>()?,
                json.len()?,
            )
        }
        _ => {
            let prefix: String = utils.getattr("ERROR_STR_PREFIX")?.extract()?;
            let error = format!("{prefix}unknown protocol format, {format}");
            return Ok((
                -1,
                PyString::new(py, &error).into_any(),
                py.None().into_bound(py),
                protocol,
                serial,
            ));
        }
    };
    let mut protect = || -> PyResult<(i32, Object<'py>, Object<'py>)> {
        let ok = PyString::new(py, "").into_any();
        if protocol
            == utils
                .getattr("ProtoId")?
                .getattr("InitConnect")?
                .extract::<u32>()?
        {
            if !config.getattr("INIT_RSA_FILE")?.eq("")? {
                let data = utils
                    .getattr("RsaCrypt")?
                    .call_method1("encrypt", (&plain,))?;
                size = data.len()?;
                return Ok((0, ok, data));
            }
        } else if encrypted {
            let method = manager.getattr("encrypt_conn_data")?;
            if let Some(data) = session_cipher(&manager, conn_id, &method, plain.as_bytes(), false)?
            {
                size = data.len();
                return Ok((0, ok, PyBytes::new(py, &data).into_any()));
            }
            let (status, message, data): (i32, Object, Object) =
                method.call1((conn_id, &plain))?.extract()?;
            size = data.len()?;
            return Ok((status, message, data));
        }
        Ok((0, ok, plain.clone().into_any()))
    };
    let (status, message, data) = match protect() {
        Ok(reply) => reply,
        Err(error) if error.is_instance_of::<PyException>(py) => {
            return Ok((
                -1,
                error.value(py).str()?.into_any(),
                py.None().into_bound(py),
                protocol,
                serial,
            ));
        }
        Err(error) => return Err(error),
    };
    if status != 0 {
        return Ok((status, message, data, protocol, serial));
    }
    let buffer;
    let transmitted = if let Ok(array) = data.downcast::<PyByteArray>() {
        buffer = array.to_vec();
        buffer.as_slice()
    } else {
        data.downcast::<PyBytes>()?.as_bytes()
    };
    let frame = packet_frame(
        protocol,
        serial,
        format as u8,
        plain.as_bytes(),
        transmitted,
        size,
    )
    .ok_or_else(|| PyValueError::new_err("OpenD frame exceeds its 32-bit length field"))?;
    Ok((
        0,
        message,
        PyBytes::new(py, &frame).into_any(),
        protocol,
        serial,
    ))
}

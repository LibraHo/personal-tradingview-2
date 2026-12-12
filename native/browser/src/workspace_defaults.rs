use serde_json::{json, Value};

pub(super) fn market(us: bool) -> Value {
    let symbols = if us {
        ["US.SNDK", "US.SNXX", "US.SNDQ", "US.SNDK"]
    } else {
        ["SH.600519", "SZ.000001", "SZ.000001", "SH.600519"]
    };
    let tiles = symbols
        .iter()
        .zip(["5m", "15m", "60m", "1m"])
        .map(|(symbol, period)| json!({"symbol":symbol,"period":period}))
        .collect::<Vec<_>>();
    let featured = &symbols[..if us { 3 } else { 0 }];
    let indicators=[("volume","VOLUME",json!({"period":20})),("vwap","VWAP",json!({"reset":"session"})),("macd","MACD",json!({"fast":12,"slow":26,"signal":9})),("bbi","BBI",json!({"periods":[3,6,12,24]}))]
        .map(|(id,name,params)|json!({"id":id,"name":name,"params":params.to_string(),"visible":true}));
    json!({"groups":[{"id":"featured","name":"精选","symbols":featured}],"selectedGroupId":"featured",
        "layout":1,"mode":if us{"all"}else{"regular"},"tiles":tiles,"indicators":indicators,
        "drawings":{},"trends":{},"fibos":{},"measures":{},"drawingsHidden":{}})
}

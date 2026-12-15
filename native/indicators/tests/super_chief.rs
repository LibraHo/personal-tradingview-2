use nas_market_indicators::{
    tdx::{Graph, Number::*, Row},
    SumMode,
};
use serde_json::{json, Value};

#[test]
fn super_chief_native_and_browser() {
    let catalog: Value =
        serde_json::from_str(include_str!("../../../app/tdx_formulas.json")).unwrap();
    let outputs = &catalog["indicators"]["SUPER_CHIEF"]["outputs"];
    let source = json!([
        catalog["nodes"],
        [outputs.as_object().unwrap().values().collect::<Vec<_>>()]
    ]);
    let graph = Graph::compile(&serde_json::to_vec(&source).unwrap()).unwrap();
    let rows: Vec<_> = (0..400)
        .map(|i| {
            let c = 25. + 10. * (i as f64 / 11.).sin();
            Row {
                values: [
                    Float(c - 0.2),
                    Float(c + 0.5),
                    Float(c - 0.6),
                    Float(c),
                    Int(100),
                    Gap,
                    Gap,
                    Gap,
                ],
                time: Some(i as f64),
                mainland: true,
            }
        })
        .collect();
    let native = graph.evaluate(0, &rows, SumMode::Compensated).unwrap();
    let browser = graph.evaluate(0, &rows, SumMode::Browser).unwrap();
    for ((key, a), b) in outputs.as_object().unwrap().keys().zip(native).zip(browser) {
        if key == "快线" {
            assert_eq!(a[32], Gap);
            assert!(a[33].present());
        }
        for (x, y) in a.iter().zip(b) {
            assert!(x == &y || x.number() == y.number(), "{key} {x:?} {y:?}");
        }
    }
}

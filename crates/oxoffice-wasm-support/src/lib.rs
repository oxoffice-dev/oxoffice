//! What the WebAssembly bindings of the three formats share: the chart data a call gives (its limits and its checks),
//! so that a chart made from JavaScript is bounded and refused with the same message in Word and in PowerPoint.

use js_sys::Array;
use wasm_bindgen::prelude::*;

/// The most categories and series a chart made from JavaScript may have.
pub const MAX_CHART_CATEGORIES: usize = 1_000;
pub const MAX_CHART_SERIES: usize = 50;

fn js_error(message: String) -> JsValue {
    js_sys::Error::new(&message).into()
}

/// The series of a chart from the categories, the names and the `values[series][category]` of a call: each a finite
/// number, one list for each series, one value for each category, within the limits.
pub fn chart_series(
    categories: &[String],
    names: Vec<String>,
    values: &Array,
) -> Result<Vec<(String, Vec<f64>)>, JsValue> {
    if categories.is_empty()
        || categories.len() > MAX_CHART_CATEGORIES
        || names.is_empty()
        || names.len() > MAX_CHART_SERIES
    {
        return Err(js_error(format!(
            "a chart has 1 to {MAX_CHART_CATEGORIES} categories and 1 to {MAX_CHART_SERIES} series, not {} and {}",
            categories.len(),
            names.len()
        )));
    }
    if values.length() as usize != names.len() {
        return Err(js_error(
            "chart values take one list of numbers for each series".to_owned(),
        ));
    }
    names
        .into_iter()
        .zip(values.iter())
        .map(|(name, row)| {
            let row: Array = row.dyn_into().map_err(|_| {
                js_error("chart values take one list of numbers for each series".to_owned())
            })?;
            if row.length() as usize != categories.len() {
                return Err(js_error(format!(
                    "the series {name} has {} values for {} categories",
                    row.length(),
                    categories.len()
                )));
            }
            let numbers = row
                .iter()
                .map(|value| {
                    value
                        .as_f64()
                        .filter(|number| number.is_finite())
                        .ok_or_else(|| {
                            js_error(format!(
                                "the series {name} has a value that is not a finite number"
                            ))
                        })
                })
                .collect::<Result<Vec<f64>, JsValue>>()?;
            Ok((name, numbers))
        })
        .collect()
}
// proof: a JS path, the chain must run

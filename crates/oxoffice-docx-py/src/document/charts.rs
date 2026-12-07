//! Charts: the chart kinds Python names, their checked inputs and the chart snapshot.

use super::*;

pub(super) fn checked_chart_inputs(
    chart_type: &Bound<'_, PyAny>,
    data: &Bound<'_, PyAny>,
) -> PyResult<(oxoffice_docx::ChartKind, oxoffice_docx::ChartData)> {
    if chart_type.is_instance_of::<pyo3::types::PyBool>() {
        return Err(PyTypeError::new_err(
            "chart type must be an XL_CHART_TYPE integer",
        ));
    }
    let value = chart_type.extract::<i64>()?;
    let kind = oxoffice_docx::ChartKind::from_xl_value(value)
        .ok_or_else(|| PyValueError::new_err(format!("unsupported XL_CHART_TYPE value {value}")))?;
    let (categories, series, number_format) =
        data.call_method0("_data")?
            .extract::<(Vec<String>, Vec<(String, Vec<f64>)>, Option<String>)>()?;
    Ok((
        kind,
        oxoffice_docx::ChartData {
            categories,
            series,
            number_format,
            ..Default::default()
        },
    ))
}

#[pymethods]
impl PyChart {
    /// The chart type as an ``XL_CHART_TYPE`` integer, or ``None`` when the chart is of a kind that has no
    /// ``XL_CHART_TYPE`` value here.
    #[getter]
    fn chart_type(&self) -> Option<i64> {
        self.chart_type
    }
    /// The category labels of the chart as a tuple of ``str``, as stored in the chart.
    #[getter]
    fn categories<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, &self.data.categories)
    }
    /// The series of the chart as a tuple of ``CategorySeriesData`` (a new tuple of snapshots on each access), each
    /// with its name and its values.
    #[getter]
    fn series<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let class = py.import("oxoffice.docx")?.getattr("CategorySeriesData")?;
        let values = self
            .data
            .series
            .iter()
            .map(|(name, values)| {
                class.call1((name, values.clone(), self.data.number_format.clone()))
            })
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, values)
    }
}

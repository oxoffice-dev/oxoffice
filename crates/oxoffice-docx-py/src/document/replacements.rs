//! Replacing text through the owner inventory: dormant, expected and scoped replacements.

use super::*;

impl PyDocument {
    /// `check` refuses a pair whose text is left out of its replacement's
    /// reach, as `Document::try_replace_all_checked` does, and gives the
    /// matches it left under `allow_unreached`.
    #[allow(clippy::type_complexity)]
    pub(super) fn dormant_replacements(
        &mut self,
        py: Python<'_>,
        pairs: &[(&str, &str, Option<usize>)],
        batch: bool,
        check: Option<oxoffice_docx::ReplaceOptions>,
    ) -> PyResult<(
        Option<(oxoffice_docx::Document, Vec<usize>)>,
        Vec<oxoffice_docx::UneditableMatch>,
    )> {
        let candidate = self.inner.clone_for_staging();
        let (changed, left) = match check {
            None => (
                py.detach(|| candidate.try_replace_all_expected_owned(pairs))
                    .map_err(|error| replacement_error_to_pyerr(py, error, batch))?
                    .map_err(|mismatch| crate::replacement_count_to_pyerr(py, &mismatch, batch))?,
                Vec::new(),
            ),
            Some(options) => {
                let (candidate, report) = py
                    .detach(|| candidate.try_replace_all_checked_owned(pairs, options))
                    .map_err(|error| docx_to_pyerr(py, error))?
                    .map_err(|refusal| crate::replacement_refusal_to_pyerr(py, refusal, batch))?;
                (
                    candidate.map(|candidate| (candidate, report.counts)),
                    report.left,
                )
            }
        };
        // No owner facts are built here: the first read builds them. Unlike
        // after open, nothing checked them first. They fail to build only when
        // a story does not list or a paragraph's XML does not parse, the two
        // checks open makes, and a replacement writes text into the runs it
        // found, which leaves both as they were. Were it ever to break one,
        // the failure would show at the next handle read, or when the saved
        // file opens, as with the CLI, rather than at the replacement. Building
        // the whole inventory of the candidate only to drop it cost more than
        // the replacement itself on a body Word saved, at every call. The debug
        // check below stands for the one release builds skip.
        #[cfg(debug_assertions)]
        if let Some((candidate, _)) = &changed
            && validate_word_facts(&self.inner, py).is_ok()
        {
            assert!(
                validate_word_facts(candidate, py).is_ok(),
                "a replacement left owner facts that do not build"
            );
        }
        Ok((changed, left))
    }

    pub(super) fn commit_dormant_replacement(
        &mut self,
        candidate: oxoffice_docx::Document,
        operation: &'static str,
    ) -> PyResult<()> {
        assert!(self.snapshot_scope.is_none());
        let prepared = self
            .revisions
            .prepare_scopes(operation, &[], &[])
            .map_err(revision_to_pyerr)?;
        self.revisions
            .commit_scopes(prepared)
            .map_err(revision_to_pyerr)?;
        self.install_inner(candidate);
        Ok(())
    }

    /// Run an ordered replacement batch that publishes only when every
    /// expected count holds, and stale live handles only when it replaced
    /// something; with the matches it left under `allow_unreached`.
    #[allow(clippy::type_complexity)]
    pub(super) fn expected_replacements(
        &mut self,
        py: Python<'_>,
        pairs: &[(&str, &str, Option<usize>)],
        batch: bool,
        check: Option<oxoffice_docx::ReplaceOptions>,
    ) -> PyResult<(
        oxoffice_docx::Document,
        Vec<usize>,
        Vec<oxoffice_docx::UneditableMatch>,
    )> {
        let mut candidate = self.inner.clone_for_staging();
        let (counts, left) = match check {
            None => (
                py.detach(|| candidate.try_replace_all_expected(pairs))
                    .map_err(|error| replacement_error_to_pyerr(py, error, batch))?
                    .map_err(|mismatch| crate::replacement_count_to_pyerr(py, &mismatch, batch))?,
                Vec::new(),
            ),
            Some(options) => {
                let report = py
                    .detach(|| candidate.try_replace_all_checked(pairs, options))
                    .map_err(|error| docx_to_pyerr(py, error))?
                    .map_err(|refusal| crate::replacement_refusal_to_pyerr(py, refusal, batch))?;
                (report.counts, report.left)
            }
        };
        Ok((candidate, counts, left))
    }

    // Both checked item and physical cell routes share singular count/error and
    // publication policy. The concrete closures are the two actual consumers.
    pub(crate) fn scoped_replacement<F>(
        &mut self,
        py: Python<'_>,
        operation: &'static str,
        mutation: F,
    ) -> PyResult<usize>
    where
        F: FnOnce(
                oxoffice_docx::Document,
            ) -> oxoffice_docx::Result<
                Result<
                    Option<(oxoffice_docx::Document, usize)>,
                    oxoffice_docx::ReplacementCountMismatch,
                >,
            > + Send,
    {
        let candidate = self.inner.clone_for_staging();
        let changed = py
            .detach(|| mutation(candidate))
            .map_err(|error| docx_to_pyerr(py, error))?
            .map_err(|mismatch| crate::replacement_count_to_pyerr(py, &mismatch, false))?;
        let Some((candidate, count)) = changed else {
            return Ok(0);
        };
        let prepared = self.prepare_word_revision(
            py,
            &candidate,
            operation,
            crate::document::WordPublication::Conservative,
        )?;
        self.commit_word_revision(prepared)?;
        self.install_inner(candidate);
        Ok(count)
    }
}

/// The error of a replacement batch, worded for a single replacement when
/// `batch` is false: without the "pair 1: " the batch names its pair by, as
/// [`crate::replacement_count_to_pyerr`] words a count.
fn replacement_error_to_pyerr(py: Python<'_>, error: oxoffice_docx::Error, batch: bool) -> PyErr {
    match error {
        oxoffice_docx::Error::Other(message) if !batch && message.starts_with("pair 1: ") => {
            docx_to_pyerr(
                py,
                oxoffice_docx::Error::Other(message["pair 1: ".len()..].to_owned()),
            )
        }
        error => docx_to_pyerr(py, error),
    }
}

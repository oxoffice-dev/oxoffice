//! The page setup of a sheet, resolved: what the sheet writes, the schema
//! defaults (ECMA-376 Part 1, 18.3.1) for what it leaves out, and the part of
//! it a sheet can be given: paper, orientation, scale and fit to pages. The
//! other page setup elements are written back as read.

use oxoffice_xlsx_oxml::Element;
use oxoffice_xlsx_oxml::page_setup::{
    CellComments, HeaderFooter, Orientation, PageBreak, PageMargins, PageOrder, PageSetup,
    PrintErrors,
};
use oxoffice_xlsx_oxml::qualified;
use oxoffice_xlsx_oxml::workbook::WorkbookXml;
use oxoffice_xlsx_oxml::worksheet::{PageSetupElements, set_fit_to_page};
use oxoffice_xlsx_oxml::xstring;

use crate::{Error, Result, WorksheetMut};

/// The largest paper id of `pageSetup paperSize` (the table of ECMA-376 Part 1).
const MAX_PAPER_SIZE: u32 = 118;
/// The scales Excel's Page Setup box takes, in percent.
const SCALES: std::ops::RangeInclusive<u32> = 10..=400;
/// The most pages across or down Excel's Page Setup box takes.
const MAX_FIT_PAGES: u32 = 32_767;

/// The parts of a sheet's page setup an edit changes; `None` leaves a part as
/// the sheet has it.
///
/// A sheet is scaled or fitted to pages, never both: `scale` is Excel's
/// "Adjust to", `fit_to_width` and `fit_to_height` its "Fit to".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageSetupPatch {
    /// The paper by its id, 1 to 118: 1 Letter, 5 Legal, 7 Executive, 8 A3,
    /// 9 A4, 11 A5, 12 B4, 13 B5. A paper given by its width and height
    /// instead is replaced.
    pub paper_size: Option<u32>,
    pub orientation: Option<Orientation>,
    /// Prints at this percent, 10 to 400, and turns off fit to pages.
    pub scale: Option<u32>,
    /// Fits the sheet to this many pages across (up to 32,767, 0 for as many
    /// as it takes) and turns fit to pages on. A side not given stays as the
    /// sheet has it, 1 when it says nothing.
    pub fit_to_width: Option<u32>,
    /// The same, down the sheet.
    pub fit_to_height: Option<u32>,
}

impl PageSetupPatch {
    fn check(&self) -> Result<()> {
        let invalid = |message: String| Err(Error::InvalidArgument(message));
        if let Some(paper) = self.paper_size
            && !(1..=MAX_PAPER_SIZE).contains(&paper)
        {
            return invalid(format!(
                "paper_size is a paper id from 1 to {MAX_PAPER_SIZE} (9 is A4, 1 is Letter), not {paper}"
            ));
        }
        if let Some(scale) = self.scale
            && !SCALES.contains(&scale)
        {
            return invalid(format!(
                "scale is a percent from {} to {}, not {scale}",
                SCALES.start(),
                SCALES.end()
            ));
        }
        for (pages, name) in [
            (self.fit_to_width, "fit_to_width"),
            (self.fit_to_height, "fit_to_height"),
        ] {
            if let Some(pages) = pages
                && pages > MAX_FIT_PAGES
            {
                return invalid(format!(
                    "{name} is a number of pages from 0 (as many as it takes) to {MAX_FIT_PAGES}, not {pages}"
                ));
            }
        }
        if self.scale.is_some() && (self.fit_to_width.is_some() || self.fit_to_height.is_some()) {
            return invalid(
                "a sheet is scaled (scale) or fitted to pages (fit_to_width, fit_to_height), not both: give one"
                    .to_owned(),
            );
        }
        Ok(())
    }

    /// Whether the sheet ends up fitted to pages (`Some(true)`), scaled
    /// (`Some(false)`), or the patch does not say.
    fn fits(&self) -> Option<bool> {
        if self.scale.is_some() {
            Some(false)
        } else if self.fit_to_width.is_some() || self.fit_to_height.is_some() {
            Some(true)
        } else {
            None
        }
    }
}

impl WorksheetMut<'_> {
    /// Changes the parts of the page setup `patch` names: the paper, the
    /// orientation, the scale, or the pages the sheet is fitted to.
    ///
    /// Written as Excel writes them, each in its own element: the paper, the
    /// orientation, the scale and the pages in `pageSetup`, and, for a fit
    /// to pages, `pageSetUpPr fitToPage` in `sheetPr` (a scale removes it).
    /// What the sheet says otherwise (margins, headers and footers, breaks,
    /// the printer settings) stays as written. A paper given by its id
    /// replaces one given by its width and height.
    pub fn set_page_setup(&mut self, patch: &PageSetupPatch) -> Result<()> {
        patch.check()?;
        self.require_worksheet("page setup")?;
        let prefix = self.prefix()?;
        let number = |value: Option<u32>| value.map(|value| value.to_string());
        let attributes = [
            ("paperSize", number(patch.paper_size)),
            (
                "orientation",
                patch
                    .orientation
                    .map(|orientation| orientation.as_str().to_owned()),
            ),
            ("scale", number(patch.scale)),
            ("fitToWidth", number(patch.fit_to_width)),
            ("fitToHeight", number(patch.fit_to_height)),
        ];
        if attributes.iter().any(|(_, value)| value.is_some()) {
            let before = self.child("pageSetup")?;
            let mut after = before
                .clone()
                .unwrap_or_else(|| Element::new(&qualified(&prefix, "pageSetup")));
            for (name, value) in &attributes {
                if let Some(value) = value {
                    after.tag.set(name, Some(value));
                }
            }
            if patch.paper_size.is_some() {
                after.tag.set("paperWidth", None);
                after.tag.set("paperHeight", None);
            }
            self.stage_child("pageSetup", &before, Some(after));
        }
        if let Some(fit) = patch.fits() {
            let before = self.child("sheetPr")?;
            let after = set_fit_to_page(before.clone(), &prefix, fit);
            self.stage_child("sheetPr", &before, after);
        }
        Ok(())
    }
}

fn flag(element: Option<&Element>, name: &str, default: bool) -> bool {
    element
        .and_then(|element| element.tag.bool(name))
        .unwrap_or(default)
}

fn number(element: Option<&Element>, name: &str, default: u32) -> u32 {
    element
        .and_then(|element| element.tag.u32(name))
        .unwrap_or(default)
}

fn breaks(element: Option<&Element>) -> Vec<PageBreak> {
    let Some(element) = element else {
        return Vec::new();
    };
    element
        .elements_named("brk")
        .map(|brk| PageBreak {
            id: brk.tag.u32("id").unwrap_or(0),
            min: brk.tag.u32("min").unwrap_or(0),
            max: brk.tag.u32("max").unwrap_or(0),
            manual: brk.tag.bool("man").unwrap_or(false),
        })
        .collect()
}

/// The page setup of the sheet at `position`, from its elements and the
/// workbook's print names.
pub(crate) fn resolve(
    elements: &PageSetupElements,
    workbook: &WorkbookXml,
    position: usize,
) -> PageSetup {
    let setup = elements.page_setup.as_ref();
    let options = elements.print_options.as_ref();
    let header_footer = elements.header_footer.as_ref();
    let text = |local: &str| {
        header_footer
            .and_then(|element| element.child(local))
            .map(|element| xstring::decode(&element.text()).into_owned())
    };
    // A name written twice for one sheet (XlsxWriter does, when a print area is
    // redefined): the last one is what Excel keeps.
    let print_name = |name: &str| {
        workbook
            .defined_names()
            .filter(|defined| {
                defined.local_sheet_id() == u32::try_from(position).ok()
                    && defined.name().eq_ignore_ascii_case(name)
            })
            .last()
            .map(|defined| defined.text())
    };
    let attribute = |name: &str| setup.and_then(|element| element.tag.get(name));
    PageSetup {
        margins: elements.page_margins.as_ref().map(|margins| {
            let side = |name: &str| margins.tag.f64(name).unwrap_or(0.0);
            PageMargins {
                left: side("left"),
                right: side("right"),
                top: side("top"),
                bottom: side("bottom"),
                header: side("header"),
                footer: side("footer"),
            }
        }),
        paper_size: number(setup, "paperSize", 1),
        paper_width: attribute("paperWidth"),
        paper_height: attribute("paperHeight"),
        orientation: match attribute("orientation").as_deref() {
            Some("portrait") => Orientation::Portrait,
            Some("landscape") => Orientation::Landscape,
            _ => Orientation::Default,
        },
        scale: number(setup, "scale", 100),
        fit_to_page: flag(
            elements
                .sheet_pr
                .as_ref()
                .and_then(|sheet_pr| sheet_pr.child("pageSetUpPr")),
            "fitToPage",
            false,
        ),
        fit_to_width: number(setup, "fitToWidth", 1),
        fit_to_height: number(setup, "fitToHeight", 1),
        first_page_number: number(setup, "firstPageNumber", 1),
        use_first_page_number: flag(setup, "useFirstPageNumber", false),
        page_order: match attribute("pageOrder").as_deref() {
            Some("overThenDown") => PageOrder::OverThenDown,
            _ => PageOrder::DownThenOver,
        },
        black_and_white: flag(setup, "blackAndWhite", false),
        draft: flag(setup, "draft", false),
        cell_comments: match attribute("cellComments").as_deref() {
            Some("asDisplayed") => CellComments::AsDisplayed,
            Some("atEnd") => CellComments::AtEnd,
            _ => CellComments::None,
        },
        errors: match attribute("errors").as_deref() {
            Some("blank") => PrintErrors::Blank,
            Some("dash") => PrintErrors::Dash,
            Some("NA") => PrintErrors::NotAvailable,
            _ => PrintErrors::Displayed,
        },
        horizontal_dpi: number(setup, "horizontalDpi", 600),
        vertical_dpi: number(setup, "verticalDpi", 600),
        copies: number(setup, "copies", 1),
        horizontal_centered: flag(options, "horizontalCentered", false),
        vertical_centered: flag(options, "verticalCentered", false),
        headings: flag(options, "headings", false),
        grid_lines: flag(options, "gridLines", false),
        header_footer: HeaderFooter {
            odd_header: text("oddHeader"),
            odd_footer: text("oddFooter"),
            even_header: text("evenHeader"),
            even_footer: text("evenFooter"),
            first_header: text("firstHeader"),
            first_footer: text("firstFooter"),
            different_odd_even: flag(header_footer, "differentOddEven", false),
            different_first: flag(header_footer, "differentFirst", false),
            scale_with_doc: flag(header_footer, "scaleWithDoc", true),
            align_with_margins: flag(header_footer, "alignWithMargins", true),
        },
        row_breaks: breaks(elements.row_breaks.as_ref()),
        column_breaks: breaks(elements.col_breaks.as_ref()),
        print_area: print_name("_xlnm.Print_Area"),
        print_titles: print_name("_xlnm.Print_Titles"),
    }
}

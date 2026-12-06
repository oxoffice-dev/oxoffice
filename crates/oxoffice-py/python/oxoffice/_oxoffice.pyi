from collections.abc import Sequence

def run_cli(argv: Sequence[str], python: str | None = None) -> int:
    """Run the oxoffice command line on ``argv``, the program name first.

    ``python`` is the interpreter that runs it, which ``oxoffice python``
    prints. Returns 0 when the command succeeds. A failure or a verdict ends
    the process with its exit status, as the native binary does.
    """

def limitations_json() -> str:
    """The known limitations of this build as a JSON array."""

def api_search_json(format: str, words: Sequence[str], doc: bool) -> str:
    """The matches of an API search as schema-1 JSON, see ``oxoffice.docx.api()``."""

def guide_json(format: str, args: Sequence[str], all: bool) -> str:
    """The sections of a guide look-up as schema-1 JSON, see ``oxoffice.docx.guide()``."""

def guide_text(format: str, args: Sequence[str], all: bool) -> str:
    """What ``oxoffice <format> guide ARGS`` prints, with ``--all`` when ``all``, the way to ask for everything
    named ``all=True``."""

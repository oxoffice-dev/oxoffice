"""Before a deck goes to Google Slides: compatibility_report("google-slides") lists what it drops, and
convert_comments("classic") turns the comments it would drop into classic ones, which Slide.classic_comments
reads back."""

from pathlib import Path

import pytest

import oxoffice.pptx as oxpptx

CORPUS = Path(__file__).resolve().parents[3] / "tests" / "corpus" / "files"
ADA = "{11111111-1111-1111-1111-111111111111}"
THREAD = "{00000000-0000-4000-8000-000000000001}"
REPLY = "{00000000-0000-4000-8000-000000000002}"


def test_comments_google_slides_would_drop_are_converted_to_classic_ones(tmp_path):
    prs = oxpptx.Presentation(CORPUS / "powerpoint" / "deck.pptx")
    prs.add_comment_author(id=ADA, name="Ada Lovelace", user_id="ada@example.com", provider_id="None",
                           initials="AL")
    slide = prs.slides[1]
    slide.add_comment(id=THREAD, author_id=ADA, created="2026-11-21T10:00:00Z", text="Check the figures")
    slide.reply_to_comment(THREAD, id=REPLY, author_id=ADA, created="2026-11-21T10:05:00Z", text="Done")
    slide.resolve_comment(THREAD)

    [item] = prs.compatibility_report("google-slides")
    assert (item.kind, item.slide, item.count, item.target) == ("modern_comments", 1, 2, "google-slides")
    assert "convert_comments" in item.hint

    converted = prs.convert_comments("classic")

    assert [(c.slide, c.id, c.parent_id, c.losses) for c in converted] == [
        (1, THREAD, None, ["resolved_state"]),
        (1, REPLY, THREAD, []),
    ]
    assert "resolved" in converted[0].loss_messages[0]
    assert slide.comments == ()
    assert prs.compatibility_report("google-slides") == ()
    path = tmp_path / "converted.pptx"
    prs.save(path)
    reopened = oxpptx.Presentation(path).slides[1]
    classic = reopened.classic_comments
    assert [(c.author, c.initials, c.idx, c.text, c.parent) for c in classic] == [
        ("Ada Lovelace", "AL", 1, "Check the figures", None),
        ("Ada Lovelace", "AL", 2, "Done", (classic[0].author_id, 1)),
    ]
    assert classic[0].date == "2026-11-21T10:00:00Z"


def test_unknown_targets_and_formats_are_refused():
    prs = oxpptx.Presentation(CORPUS / "powerpoint" / "deck.pptx")
    with pytest.raises(ValueError, match="google-slides"):
        prs.compatibility_report("keynote")
    with pytest.raises(ValueError, match="classic"):
        prs.convert_comments("modern")

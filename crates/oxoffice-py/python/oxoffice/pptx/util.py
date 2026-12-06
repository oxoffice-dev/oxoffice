"""Length values used by the public oxoffice.pptx API.

This module has only ``Length``, ``Inches`` and ``Pt``: the other python-pptx helpers (``Emu``, ``Cm``, ``Mm``) do
not exist here.
"""


class Length(int):
    """An integer length measured in English Metric Units (EMU).

    Every EMU length argument takes a Length as given, or a bare int as EMU. A
    bare int that would round to zero hundredths of a point, where font sizes
    and spacing are stored, is refused, and so are bool and float, except that
    a float space_before or space_after is a line multiple. line_spacing and
    bullet_size, where a bare number is a multiple, are not EMU length
    arguments.
    """

    _EMUS_PER_INCH = 914400
    _EMUS_PER_PT = 12700

    @property
    def inches(self) -> float:
        """The length in inches, as a ``float``."""

        return int(self) / self._EMUS_PER_INCH

    @property
    def pt(self) -> float:
        """The length in points, as a ``float``."""

        return int(self) / self._EMUS_PER_PT

    @property
    def emu(self) -> int:
        """The length in EMU, as an ``int``."""

        return int(self)


class Inches(Length):
    """A length constructed from inches."""

    def __new__(cls, inches: float) -> "Inches":
        return super().__new__(cls, int(inches * cls._EMUS_PER_INCH))


class Pt(Length):
    """A length constructed from points."""

    def __new__(cls, points: float) -> "Pt":
        return super().__new__(cls, int(points * cls._EMUS_PER_PT))


__all__ = ["Length", "Inches", "Pt"]

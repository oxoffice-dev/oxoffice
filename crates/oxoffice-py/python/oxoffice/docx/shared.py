"""Unit and color values shared by the public oxoffice.docx API."""


def _truncating_division(value: int, divisor: int) -> int:
    """Divide integers with truncation toward zero."""

    quotient = abs(value) // divisor
    return -quotient if value < 0 else quotient


class Length(int):
    """An integer length measured in English Metric Units (EMU).

    Every EMU length argument takes a Length as given, or a bare int as EMU. A
    bare int that would round to zero in the unit the property is stored in,
    twips or half-points, is refused, and so are bool and float. line_spacing,
    where a bare number is a line multiple, and border sizes, in eighths of a
    point, are not EMU length arguments.

    Build a length with ``Pt``, ``Inches``, ``Cm``, ``Mm``, ``Twips`` or ``Emu``; each also has the readings
    ``.pt``, ``.inches``, ``.cm``, ``.mm``, ``.twips`` and ``.emu``. Widths, margins and sizes read back as a
    ``Length``.
    """

    _EMUS_PER_INCH = 914400
    _EMUS_PER_CM = 360000
    _EMUS_PER_MM = 36000
    _EMUS_PER_PT = 12700
    _EMUS_PER_TWIP = 635

    @property
    def inches(self) -> float:
        """Return this length in inches."""

        return int(self) / self._EMUS_PER_INCH

    @property
    def cm(self) -> float:
        """Return this length in centimetres."""

        return int(self) / self._EMUS_PER_CM

    @property
    def mm(self) -> float:
        """Return this length in millimetres."""

        return int(self) / self._EMUS_PER_MM

    @property
    def pt(self) -> float:
        """Return this length in points."""

        return int(self) / self._EMUS_PER_PT

    @property
    def emu(self) -> int:
        """Return this length in English Metric Units."""

        return int(self)

    @property
    def twips(self) -> int:
        """Return this length in twips, truncated toward zero."""

        return _truncating_division(int(self), self._EMUS_PER_TWIP)


class Inches(Length):
    """A length constructed from inches."""

    def __new__(cls, inches: float) -> "Inches":
        return super().__new__(cls, int(inches * cls._EMUS_PER_INCH))


class Cm(Length):
    """A length constructed from centimetres."""

    def __new__(cls, cm: float) -> "Cm":
        return super().__new__(cls, int(cm * cls._EMUS_PER_CM))


class Mm(Length):
    """A length constructed from millimetres."""

    def __new__(cls, mm: float) -> "Mm":
        return super().__new__(cls, int(mm * cls._EMUS_PER_MM))


class Pt(Length):
    """A length constructed from points."""

    def __new__(cls, points: float) -> "Pt":
        return super().__new__(cls, int(points * cls._EMUS_PER_PT))


class Twips(Length):
    """A length constructed from twentieths of a point."""

    def __new__(cls, twips: float) -> "Twips":
        return super().__new__(cls, int(twips * cls._EMUS_PER_TWIP))


class Emu(Length):
    """A length constructed directly from English Metric Units."""

    def __new__(cls, emu: float) -> "Emu":
        return super().__new__(cls, int(emu))


class RGBColor(tuple[int, int, int]):
    """An immutable red, green, blue color triple.

    Wherever a color is set, pass an ``RGBColor``, a six-digit hex string with or without ``#``, or an ``(r, g, b)``
    triple. A color reads back as an ``RGBColor``, a tuple whose ``str()`` is the hex string (``"7B1E3A"``). A value
    of the wrong type raises ``TypeError``, a malformed one ``ValueError``.
    """

    def __new__(cls, r: int, g: int, b: int) -> "RGBColor":
        channels = (r, g, b)
        if any(not isinstance(channel, int) or not 0 <= channel <= 255 for channel in channels):
            raise ValueError("RGB color channels must be integers from 0 to 255")
        return super().__new__(cls, channels)

    @classmethod
    def from_string(cls, value: str) -> "RGBColor":
        """Create a color from a six-character hexadecimal string."""

        if not isinstance(value, str):
            raise TypeError(f"RGBColor.from_string accepts a six-digit ASCII hex string with optional #, got {type(value).__name__}")
        source = value.removeprefix("#")
        if len(source) != 6 or any(character not in "0123456789abcdefABCDEF" for character in source):
            raise ValueError("RGBColor.from_string requires exactly six ASCII hexadecimal digits with an optional single #")
        return cls(*(int(source[offset : offset + 2], 16) for offset in (0, 2, 4)))

    def __str__(self) -> str:
        return "%02X%02X%02X" % self


__all__ = ["Length", "Inches", "Cm", "Mm", "Pt", "Emu", "RGBColor"]

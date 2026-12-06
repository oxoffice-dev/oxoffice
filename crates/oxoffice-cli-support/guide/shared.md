## Python

`"$(oxoffice python)" script.py` runs a script with the Python that imports this oxoffice, also when only the command
is on PATH (a uv or pixi global tool). The standalone binary has none: it says so. `oxoffice {format} api WORD...`
looks a name up; in Python, `oxoffice.{format}.api("word")`, and `oxoffice.{format}.guide(...)` for this guide.

## Reporting a bug or a missing feature

When oxoffice fails, refuses, loses data, renders or calculates wrong, or lacks an API you needed, and
`oxoffice limitations {format}` does not list it: reduce it to a neutral reproduction, a short script that builds its
own input and prints the wrong result next to the expected one, never the user's file, text, figures, names or paths.
Ask the user, then write it as `oxoffice-findings/YYYY-MM-DD-<slug>.md` in the working folder (what, expected,
observed, the script, `oxoffice --version`), or give it in the reply. Do not open issues yourself.

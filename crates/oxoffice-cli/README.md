# oxoffice-cli

The `oxoffice` command line. One binary carries the three document families:

```bash
oxoffice docx --help    # Word documents
oxoffice pptx --help    # PowerPoint presentations
oxoffice xlsx --help    # Excel workbooks
```

`oxoffice docx` is the command tree of `oxoffice-docx-cli`,
`oxoffice pptx` the one of `oxoffice-pptx-cli` and `oxoffice xlsx` the one
of `oxoffice-xlsx-cli`. Exit statuses, standard
output and error behaviour are theirs.

## Passwords

A password is never an argument, where it would land in the shell history.

- A password-protected input of any command is opened with the password in
  the `OXOFFICE_PASSWORD` environment variable. A file that is not protected
  opens as usual, whether or not the variable is set.
- `--encrypt` (accepted anywhere on the command line) protects the document
  or workbook the command writes. Its password is `OXOFFICE_NEW_PASSWORD`,
  else `OXOFFICE_PASSWORD`. Without `--encrypt`, a document or workbook opened
  with a password is written with the same password; `--decrypt` writes it
  plain. A plain input gives a plain output.
- A protected input with no password set, a wrong password and `--encrypt`
  with no password are refused with a plain message, and nothing is written.

```bash
export OXOFFICE_PASSWORD=...
oxoffice docx text locked.docx
oxoffice docx replace locked.docx -p Draft -v Final --encrypt -o final.docx
```

# Label font

`BarlowSemiCondensed-Bold-Latin.ttf` is Barlow Semi Condensed Bold by The Barlow Project Authors
(https://github.com/jpt/barlow), under the SIL Open Font License 1.1 (`OFL.txt`), cut down to the
Latin characters label tabs use, without hinting or layout tables. Made from Google Fonts'
`BarlowSemiCondensed-Bold.ttf` with fontTools:

```
pyftsubset BarlowSemiCondensed-Bold.ttf \
  --unicodes='U+0020-007E,U+00A0-00FF,U+0131,U+0152-0153,U+2013-2014,U+2018-2019,U+201C-201D,U+2022,U+2026,U+20AC,U+2122,U+2190-2193,U+2248,U+2264-2265' \
  --layout-features='' --no-hinting --desubroutinize \
  --drop-tables+=GSUB,GPOS,GDEF,DSIG,STAT --name-IDs='0,1,2,13,14' \
  --output-file=BarlowSemiCondensed-Bold-Latin.ttf
```

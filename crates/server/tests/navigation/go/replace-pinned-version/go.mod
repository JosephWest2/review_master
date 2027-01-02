module ex.org/app

go 1.16

require (
    ex.org/a v1.0.0
    ex.org/any v1.0.0
    ex.org/cert v1.0.6
    ex.org/fall v1.3.0
    ex.org/other v1.3.0
    ex.org/pair v1.2.0
    ex.org/same v1.2.0
)

// Go follows a replacement of one version only when it selects that version.
// dep and both come in through ./a, at a version this file does not say.
replace ex.org/a => ./a
replace ex.org/any => ./any
replace ex.org/both => ./bothall
replace ex.org/both v1.2.0 => ./both12
replace ex.org/cert v1.0.2 => ./cert102
replace ex.org/cert v1.0.6 => ./cert106
replace ex.org/dep v1.2.0 => ./dep
replace ex.org/fall v1.2.0 => ./fall12
replace ex.org/fall => ./fallall
replace ex.org/other v1.2.0 => ./other
replace ex.org/pair v1.2.0 => ./pair12
replace ex.org/pair => ./pairall
replace ex.org/same v1.2.0 => ./same
replace ex.org/slash => "./slash//in" // a quoted path keeps its "//"

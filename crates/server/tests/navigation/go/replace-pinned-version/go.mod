module ex.org/app

go 1.16

require (
    ex.org/a v1.0.0
    ex.org/same v1.2.0
    ex.org/other v1.3.0
    ex.org/any v1.0.0
    ex.org/ind v1.4.0 // indirect
    ex.org/pair v1.2.0
    ex.org/riap v1.2.0
    ex.org/twice v1.3.0
    ex.org/twice v1.2.0
    ex.org/short v1.2
    ex.org/query v1.2.0
    ex.org/cert v1.0.6
    ex.org/twin v1.2.0
    ex.org/twin v1.2.0
    ex.org/fall v1.3.0
)

// Go follows a replacement of one version only when it selects that version.
// Modules this file does not require (dep, both, htob, two, gone, samedir,
// pinsame) come in through ./a, at a version this file does not say.
replace ex.org/a => ./a
replace ex.org/same v1.2.0 => ./same
replace ex.org/other v1.2.0 => ./other
replace ex.org/any => ./any
replace ex.org/ind v1.4.0 => ./ind
replace ex.org/dep v1.2.0 => ./dep
replace ex.org/both => ./bothall
replace ex.org/both v1.2.0 => ./both12
replace ex.org/htob v1.2.0 => ./htob12
replace ex.org/htob => ./htoball
replace ex.org/pair v1.2.0 => ./pair12
replace ex.org/pair => ./pairall
replace ex.org/riap => ./riapall
replace ex.org/riap v1.2.0 => ./riap12
replace ex.org/two v1.0.0 => ./two10
replace ex.org/two v1.2.0 => ./two12
replace ex.org/twice v1.2.0 => ./twice
replace ex.org/short v1.2.0 => ./short
replace ex.org/query v1.2 => ./query
replace ex.org/gone v1.0.0 => ./gone10
replace ex.org/gone v1.2.0 => ./gone12
replace ex.org/cert v1.0.2 => ./cert102
replace ex.org/cert v1.0.6 => ./cert106
replace ex.org/twin v1.2.0 => ./twin
replace ex.org/fall v1.2.0 => ./fall12
replace ex.org/fall => ./fallall
replace ex.org/samedir => ./samedir
replace ex.org/samedir v1.2.0 => ./samedir
replace ex.org/pinsame v1.0.0 => ./pinsame
replace ex.org/pinsame v1.2.0 => ./pinsame
replace ex.org/slash => "./slash//in" // a quoted path keeps its "//"

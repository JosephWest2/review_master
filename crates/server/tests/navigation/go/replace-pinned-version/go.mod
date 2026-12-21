module ex.org/app

go 1.22

require (
    ex.org/same v1.2.0
    ex.org/other v1.3.0
    ex.org/any v1.0.0
    ex.org/ind v1.4.0 // indirect
)

// Go uses a pinned replacement only for the version it selects.
replace ex.org/same v1.2.0 => ./same

replace ex.org/other v1.2.0 => ./other

replace ex.org/any => ./any

replace ex.org/ind v1.4.0 => ./ind

// Not required here: a dependency requires it, at a version this file
// does not say.
replace ex.org/dep v1.0.0 => ./dep

module ex.org/e/server/v3

go 1.22

require ex.org/e/api/v3 v3.6.0

replace (
    ex.org/e/api/v3 => ../api
)

// A guard against importing the root module: a shorter path than the
// server's own, which must not capture the server's packages.
replace ex.org/e => ./FORBIDDEN_DEPENDENCY

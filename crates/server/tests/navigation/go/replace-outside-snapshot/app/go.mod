module ex.org/app

go 1.22

require (
    ex.org/lib v1.0.0
    ex.org/fork v1.0.0
)

replace ex.org/lib => ../../lib

replace ex.org/fork => example.com/fork v1.2.0

replace ex.org/gen => ../gen

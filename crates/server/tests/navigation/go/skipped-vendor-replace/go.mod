module ex.org/r

go 1.21

require (
    ex.org/d v1.0.0
    ex.org/fork v1.0.0
    ex.org/late v1.0.0
)

replace ex.org/d => ./d

replace ex.org/fork => example.com/fork v1.0.0

replace ex.org/late => ./late

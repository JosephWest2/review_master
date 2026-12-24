module ex.org/app

go 1.22

require (
    ex.org/a v1.0.0
    ex.org/c v1.0.0
    ex.org/d v1.0.0
    ex.org/f v1.0.0
)

replace ex.org/a => ../a

replace ex.org/c => ../c

replace ex.org/d => ../d

replace ex.org/f => example.com/fork v1.0.0

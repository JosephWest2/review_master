module ex.org/app

go 1.22

require (
    ex.org/a v1.0.0
    ex.org/b v1.0.0
    ex.org/c v1.0.0
    ex.org/d v1.0.0
    ex.org/e v1.0.0
    ex.org/k v1.0.0
    ex.org/n v1.0.0
)

replace ex.org/a => ../a

replace ex.org/b => ../b

replace ex.org/c => ../c

replace ex.org/d => ../d

replace ex.org/e v1.0.0 => ../e

replace ex.org/k => ../k

replace ex.org/n => ../n

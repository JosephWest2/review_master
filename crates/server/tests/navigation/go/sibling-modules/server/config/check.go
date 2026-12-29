// entry: go.imp.module-replace-directory
package config

import (
    "github.com/cheggaaa/pb/v3"

    v3 "ex.org/e/api/v3/version"
)

// The alias v3 names the sibling module's package, never pb/v3.
var cluster = v3.Cluster
//            ^ jump server/config/check.go:7
//               ^ jump cluster
var bar = pb.New
//           ^ outside

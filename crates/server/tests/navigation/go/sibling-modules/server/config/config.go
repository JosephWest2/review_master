// entry: go.imp.module-replace-directory
package config

import (
    "ex.org/e/api/v3/version"
    "ex.org/e/server/v3/storage/datadir"
)

func dir() string { return datadir.ToMemberDir(version.Cluster) }
//                                 ^ jump to-member
//                                                     ^ jump cluster

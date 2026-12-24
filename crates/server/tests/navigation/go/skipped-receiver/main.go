package main

// entry: all.def.skipped-file-marks-side-incomplete
import (
    "ext.io/yaml/v3"
    "gopkg.in/toml.v2"
    "ext.io/json/v2"
)

func main() {
    yaml.Encode()
    //   ^ list encode
    yamlv3.Setup()
    toml.Decode()
    //   ^ list decode
    tomlv2.Setup()
    json.Marshal()
    //   ^ outside; clear without other.go
}

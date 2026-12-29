package main

type codec struct{}

func (codec) Encode() {}
//           ^ def encode
func (codec) Decode() {}
//           ^ def decode

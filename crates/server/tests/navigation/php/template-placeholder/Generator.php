<?php
// entry: all.def.goto-labels
//
// A template's `{{ rootNamespace }}` is not a label, even where error
// recovery reads it as one.
class Generator {
    protected function rootNamespace() { return 'App\\'; }
    //                 ^ def method
}

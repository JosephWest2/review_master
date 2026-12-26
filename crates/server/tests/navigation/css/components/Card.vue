<!-- entry: css.def.components -->
<script setup>
const files = import.meta.glob("./*.svg"), n = 1;
const width = n ? --count : 0;
const open = ["<!--", /<!--/];
function less() { --count; }
//                  ^ plain text
</script>
<template>
    <input accept="image/*" style="--accent: red; color: var(--tint)">
    <!--                              ^ def accent -->
    <!--                                                       ^ jump tint -->
    <p :style="{ '--tint': tint }">{{ width }}</p>
    <b style='--single: 1; order: var(--single)'/><!-- <i style="--accent: blue; color: var(--tint)"> -->
    <!--         ^ def single -->
    <!--                                 ^ jump single -->
    <!--                                                           ^ plain text -->
    <!--                                                                                      ^ plain text -->
</template>
<style scoped>
.card { --tint: navy; color: var(--accent); }
/*         ^ def tint */
/*                                 ^ jump accent */
</style>

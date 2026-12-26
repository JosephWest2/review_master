<!-- entry: css.def.components -->
<script setup>
const files = import.meta.glob("./*.svg"), n = 1;
const width = n ? --count : 0;
</script>
<template>
    <input accept="image/*" style="--accent: red; color: var(--tint)">
    <!--                              ^ def accent -->
    <!--                                                       ^ jump tint -->
    <p :style="{ '--tint': tint }">{{ width }}</p>
</template>
<style scoped>
.card { --tint: navy; color: var(--accent); }
/*         ^ def tint */
/*                                 ^ jump accent */
</style>

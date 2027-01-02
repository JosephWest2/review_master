<!-- entry: css.def.interpolation -->
<script setup>
const selector = `.${p}--btn:hover`;
//                       ^ plain text
const plain = `${p.replace(/'/g, "")}`;
</script>
<style lang="scss">
.#{$p}--btn:hover { margin: var(--size); }
/*       ^ plain text */
/*                                ^ jump size */
.g { .h { color: red; } --quoted: 1; order: var(--quoted); }
/*                          ^ def quoted */
/*                                                ^ jump quoted */
</style>

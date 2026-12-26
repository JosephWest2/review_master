<!-- entry: css.def.interpolation -->
<script setup>
const selector = `.${p}--btn:hover`;
//                       ^ plain text
</script>
<style lang="scss">
.#{$p}--btn:hover { margin: var(--size); }
/*       ^ plain text */
/*                                ^ jump size */
</style>

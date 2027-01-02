/** A count such as "1/4 read", spoken as "1 of 4 read". */
export function Count(props: { n: number; total: number; unit: string }) {
  return (
    <span
      role="img"
      aria-label={`${props.n} of ${props.total} ${props.unit}`}
    >{`${props.n}/${props.total} ${props.unit}`}</span>
  );
}

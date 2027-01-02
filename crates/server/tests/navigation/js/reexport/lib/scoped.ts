import { beta } from "./b";

namespace Inner {
  export function beta() {}
}

declare module "./elsewhere" {
  function beta(): void;
}

export { beta };

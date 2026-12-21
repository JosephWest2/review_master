import { element } from "./paint";
import { signatureCode } from "./signature";

// Hover and pinned results use the same declaration, syntax and path.
export function candidateContent(path: string, line: number, form: string) {
  const code = signatureCode(form, path.split(".").pop());
  const at = element("span", "candidatePath");
  at.append(element("bdi", "cut", path), element("span", "", `:${line}`));
  return [code, at];
}

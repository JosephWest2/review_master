import { element } from "./paint";
import { signatureCode } from "./signature";

export const choicesTitle = (several: string, total: string | number) =>
  String(total) === "1" ? "Possible definition" : `${several} definitions`;

// Hover and pinned results use the same declaration, syntax and path.
export function candidateContent(path: string, line: number, form: string) {
  const code = signatureCode(form, path.split(".").pop());
  const at = element("span", "candidatePath");
  at.append(element("bdi", "cut", path), element("span", "", `:${line}`));
  return [code, at];
}

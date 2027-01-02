// entry: js.imp.default-import-relative
//
// A JSX attribute names a property of the component, never an import of
// the same spelling, even one that names a whole module.
import anonymous from "./anonymous";
import View from "./widget";

export const page = <View anonymous={anonymous} />;
//                   ^ jump Widget
//                        ^ nothing
//                                   ^ jump anonymous.js

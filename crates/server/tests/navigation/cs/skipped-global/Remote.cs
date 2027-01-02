// entry: all.def.skipped-file-marks-side-incomplete
using Remote = Elsewhere.External;
class Client { Remote item; }
//             ^ outside; marked without Alias.cs

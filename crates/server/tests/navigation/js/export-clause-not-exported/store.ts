function read() {}
//       ^ def read

const limit = 3;
//    ^ def limit

function write() {}
//       ^ def write

function hidden() {}
//       ^ def hidden

// Neither an object's method nor a block's declaration is the module's `read`.
export const table = { read() {}, limit: 2 };
table.read = () => {};
if (table) {
  function read() {}
  const limit = 4;
}

export { read, limit, write as save };

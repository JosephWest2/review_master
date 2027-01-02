// entry: c.def.prototype-and-definition-listed
//
// Control: a C++ header read with the C grammar, as one that neither grammar
// parses is. Overloads, and methods of two classes that error recovery left
// at file scope, share a name without being one function, so each stays a
// list.
void post_tasks(std::vector<server_task> && tasks, const session & s = {});
parser sequence();
//     ^ def sequence-none
//     ^ list sequence-none, sequence-ids
parser sequence(const std::vector<parser_id> & parsers) { return add(parsers); }
//     ^ def sequence-ids
//     ^ list sequence-none, sequence-ids

int get_new_id();
//  ^ def queue-id
//  ^ list queue-id, reader-id

int get_new_id() { return queue_tasks.get_new_id(); }
//  ^ def reader-id
//  ^ list queue-id, reader-id

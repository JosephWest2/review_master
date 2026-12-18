// entry: js.def.jsx-attribute-name
//
// In `<Card title={title} />` the first title is the name of the component's
// prop. Only the one in braces is the parameter.
function Card({ title }) {
    //          ^ def prop
    return <h1>{title}</h1>;
}

function Page(title) {
    //        ^ def param
    return <Card title={title} />;
    //           ^ jump prop or nothing; known failure: gets jump param
    //                  ^ jump param
}

// Control: an attribute whose name matches nothing in scope.
function Other(heading) {
    return <Card label={heading} />;
    //           ^ nothing
}

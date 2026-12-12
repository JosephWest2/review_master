import { render } from "solid-js/web";

function App() {
  return (
    <main>
      <h1>Review Master</h1>
    </main>
  );
}

const root = document.getElementById("root");
if (root) render(App, root);

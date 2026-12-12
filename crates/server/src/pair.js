const [ticket, review] = location.hash.slice(1).split("/");
history.replaceState(null, "", "/pair");
fetch("/pair", { method: "POST", body: ticket })
  .then((response) => {
    if (!response.ok) throw Error();
    location.replace(/^rv_[0-9a-f]+$/.test(review) ? "/r/" + review : "/");
  })
  .catch(() => { document.body.textContent = "Run rvw open to pair this browser again."; });

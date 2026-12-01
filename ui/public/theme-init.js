(() => {
  try {
    const pref = localStorage.getItem("mailroom.theme");
    const theme =
      pref === "dark" || pref === "light"
        ? pref
        : window.matchMedia("(prefers-color-scheme: dark)").matches
          ? "dark"
          : "light";
    document.documentElement.dataset.theme = theme;
  } catch {
    // Ignore storage access errors under strict privacy settings.
  }
})();

// The colour theme the visitor chose, applied before the page is drawn: this is a small classic script that index.html
// loads first, because the page's inline scripts are not allowed (content security policy) and its modules run after
// the first paint (a light flash before a dark page). No choice stored, or no storage at all (private windows, blocked
// site data): `data-theme` is left off and the page follows the system. The switch itself is in app.js.
(function () {
  try {
    var chosen = localStorage.getItem("oxoffice-theme");
    if (chosen === "light" || chosen === "dark") document.documentElement.setAttribute("data-theme", chosen);
  } catch (error) {
    // The page follows the system.
  }
})();

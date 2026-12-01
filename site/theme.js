// The colour theme the visitor chose, applied before the page is drawn: this is a small classic script that index.html
// loads first, because the page's inline scripts are not allowed (content security policy) and its modules run after
// the first paint (a light flash before a dark page). No choice stored, or no storage at all (private windows, blocked
// site data): `data-theme` is left off and the page follows the system. The switch itself is in app.js; its buttons
// are marked here as soon as they are parsed, because app.js waits for the build's description before it runs and the
// switch must not show the wrong choice meanwhile.
(function () {
  var shown = "system";
  try {
    var chosen = localStorage.getItem("oxoffice-theme");
    if (chosen === "light" || chosen === "dark") {
      document.documentElement.setAttribute("data-theme", chosen);
      shown = chosen;
    }
  } catch (error) {
    // The page follows the system.
  }
  document.addEventListener("DOMContentLoaded", function () {
    var buttons = document.querySelectorAll("[data-theme-choice]");
    for (var at = 0; at < buttons.length; at += 1) {
      buttons[at].setAttribute("aria-pressed", String(buttons[at].getAttribute("data-theme-choice") === shown));
    }
  });
})();

    // ---- Squad tools and the manager unsackable flag ----
    // Squad tools write fields with in-game evidence (morale byte, contract expiry year) for every player in
    // the club's squad, one transaction per player. Unsackable is a candidate flag: opt-in only.
    function squadToolClubId() { return state.activeClub?.club_id ?? null; }

    function squadToolBody(clubId, tool, yearsText) {
      if (!["inspire", "destroy", "renew"].includes(tool)) throw new Error("Unknown squad tool");
      const body = { club_id: clubId, tool };
      if (tool === "renew") {
        const years = Number(yearsText);
        if (!Number.isInteger(years) || years < 1 || years > 10) throw new Error("Renew needs a whole number of years from 1 to 10");
        body.years = years;
      }
      return body;
    }

    async function squadToolPost(url, payload) {
      const res = await fetch(url, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(payload) });
      let data = {};
      try { data = await res.json(); } catch (_) { /* non-JSON error body */ }
      if (!res.ok) throw new Error(data.message || "Request failed");
      return data;
    }

    async function applySquadTool(tool) {
      const clubId = squadToolClubId();
      const status = document.getElementById("squad-tools-status");
      if (!state.connected) { showToast("Attach to FM26 first", "error"); return false; }
      if (clubId === null || clubId <= 0) { showToast("Select a club first", "error"); return false; }
      let body;
      try { body = squadToolBody(clubId, tool, document.getElementById("squad-tools-years")?.value ?? ""); }
      catch (error) { showToast(error.message, "error"); return false; }
      if (document.getElementById("squad-tools-all")?.checked) body.all_squads = true;
      const scope = body.all_squads ? "squads" : "squad";
      const club = state.activeClub?.club_name || "this club";
      const what = tool === "inspire" ? "set morale to 20/20 for" : tool === "destroy" ? "set morale to 1/20 for" : `extend contracts by ${body.years} year(s) for`;
      if (typeof confirm === "function" && !confirm(`This will ${what} every player in ${club}'s ${scope} now. Continue?`)) return false;
      try {
        const data = await squadToolPost("/api/club/squad-tool", body);
        if (status) status.textContent = data.message || "Done";
        showToast(data.message || "Squad tool applied", "success");
        return true;
      } catch (error) {
        if (status) status.textContent = error.message;
        showToast(error.message, "error");
        return false;
      }
    }

    function updateUnsackableButtons() {
      const on = !!document.getElementById("unsackable-experimental")?.checked && !!state.connected;
      ["unsackable-on", "unsackable-off"].forEach(id => { const el = document.getElementById(id); if (el) el.disabled = !on; });
    }

    async function loadUnsackable() {
      const label = document.getElementById("unsackable-state");
      if (!state.connected) { if (label) label.textContent = "Unavailable: attach to FM26 first"; return false; }
      try {
        const res = await fetch("/api/manager/unsackable");
        const data = await res.json();
        if (!res.ok) throw new Error(data.message || "Request failed");
        if (label) label.textContent = data.enabled ? "Flag is set (unverified)" : "Flag is not set (unverified)";
        return true;
      } catch (error) {
        if (label) label.textContent = `Unavailable: ${error.message}`;
        return false;
      }
    }

    async function setUnsackable(enabled) {
      if (!document.getElementById("unsackable-experimental")?.checked) { showToast("Enable the experimental unsackable flag first", "error"); return false; }
      if (typeof confirm === "function" && !confirm(`${enabled ? "Set" : "Clear"} the candidate unsackable flag on your manager now? It has not been checked in game.`)) return false;
      const label = document.getElementById("unsackable-state");
      try {
        const data = await squadToolPost("/api/manager/unsackable", { enabled: !!enabled, experimental: true });
        if (label) label.textContent = data.enabled ? "Flag is set (unverified)" : "Flag is not set (unverified)";
        showToast("Unsackable flag written and read back", "success");
        return true;
      } catch (error) {
        showToast(error.message, "error");
        return false;
      }
    }

    // ---- Register anytime on every competition the club is in ----
    // The server finds the club's competitions natively (league table row or the team's current-league
    // pointer) and opens each stage gate plus the shared manager bits, with readback and rollback.
    function clubRegistrationRows(competitions) {
      return (competitions || []).map(c => {
        const name = c.name || `Competition ${c.comp_index}`;
        const gate = c.gate_after === true ? "open" : c.gate_after === false ? "closed" : "no active stage";
        const proof = c.confirmed ? (c.in_league_table ? "league table" : "current league") : "linked, not proven";
        const deadline = c.no_deadline_rule === true ? ", no deadline" : "";
        return `${name}: ${c.action}, gate ${gate}${deadline} (${proof})${c.reason ? ` - ${c.reason}` : ""}`;
      });
    }

    async function setClubRegistrationAnytime(enabled) {
      const clubId = state.activeClub?.club_id ?? null;
      const status = document.getElementById("club-registration-status");
      const list = document.getElementById("club-registration-list");
      if (!state.connected) { showToast("Attach to FM26 first", "error"); return false; }
      if (clubId === null || clubId <= 0) { showToast("Select a club first", "error"); return false; }
      const club = state.activeClub?.club_name || "this club";
      const what = enabled ? "allow registration anytime on every competition" : "restore the registration rules FMLE changed on every competition";
      if (typeof confirm === "function" && !confirm(`This will ${what} of ${club} now. Continue?`)) return false;
      try {
        const res = await fetch("/api/club/registration", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ club_id: clubId, enabled: !!enabled }) });
        let data = {};
        try { data = await res.json(); } catch (_) { /* non-JSON error body */ }
        if (!res.ok) throw new Error(data.message || "Request failed");
        if (status) status.textContent = `${data.message} Manager registration bit ${data.manager_flag ? "on" : "off"}, squad number bit ${data.squad_number_flag ? "on" : "off"}.`;
        if (list) list.textContent = clubRegistrationRows(data.competitions).join("\n");
        showToast(data.message || "Done", "success");
        return true;
      } catch (error) {
        if (status) status.textContent = error.message;
        showToast(error.message, "error");
        return false;
      }
    }

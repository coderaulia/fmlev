    // ---- Injuries, fitness and unhappiness (experimental native writes, applied at once) ----
    let playerWelfare = null;
    let playerWelfareRequest = null;

    function welfareText(w) {
      const percent = v => `${Math.round(v / 100)}%`;
      const injuries = w.injuries.length
        ? w.injuries.map(i => `${i.name || "Injury"}, ${i.days_left} day${i.days_left === 1 ? "" : "s"} left`).join("; ")
        : "No injury";
      return `${injuries}. Condition ${percent(w.condition)}, match sharpness ${percent(w.match_sharpness)}. Open unhappiness events: ${w.open_concerns}.`;
    }

    function renderPlayerWelfare(message) {
      const status = document.getElementById("player-welfare-status");
      const current = playerWelfare?.player_id === state.activePlayer?.id ? playerWelfare : null;
      const busy = !state.connected || !state.activePlayer || !!playerWelfareRequest;
      ["player-heal", "player-clear-unhappiness"].forEach(id => { const el = document.getElementById(id); if (el) el.disabled = busy; });
      if (current && state.connected) renderPlayerFitness(state.activePlayer);
      if (status) status.innerText = message || (current ? welfareText(current.welfare) : "Read the player's injuries, fitness and unhappiness.");
    }

    // Injury badge and fitness bars. Live values come only from the native read, never from placeholders.
    function renderPlayerFitness(player) {
      const native = playerWelfare?.player_id === player.id ? playerWelfare.welfare : null;
      const known = !state.connected || !!native;
      const values = state.connected ? { condition: native?.condition, sharpness: native?.match_sharpness } : player;
      const injured = state.connected ? native?.injuries.length > 0 : player.is_injured;
      const badge = document.getElementById("player-injury");
      if (badge) {
        badge.className = `pill-badge ${!known ? "badge-muted" : injured ? "badge-injured" : "badge-fit"}`;
        badge.innerText = !known ? "Fitness not read" : injured ? "🩹 Injured" : "💚 Not injured";
      }
      for (const key of ["condition", "sharpness"]) {
        const percent = known ? `${Math.round((values[key] ?? 0) / 100)}%` : null;
        const text = document.getElementById(`disp-${key}-pct`), bar = document.getElementById(`fill-${key}`);
        if (text) text.innerText = percent ?? "—";
        if (bar) bar.style.width = percent ?? "0%";
      }
    }

    function clearPlayerWelfare() {
      playerWelfare = null;
      renderPlayerWelfare();
    }

    async function requestWelfare(url, method, body) {
      const res = await fetch(url, { method, headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });
      const data = await readJson(res);
      if (!res.ok) throw new Error(data.message || "Injury and happiness request failed");
      return data;
    }

    // Shared by Read and the two actions: ignores answers for a player who is no longer open.
    async function runPlayerWelfare(job, quiet = false) {
      const player = state.activePlayer;
      if (!state.connected || !player?.id) { showToast("Attach to FM26 and open a player first", "error"); return false; }
      if (playerWelfareRequest) return false;
      playerWelfareRequest = player;
      renderPlayerWelfare();
      let message;
      try {
        const [data, done] = await job(player);
        if (data.player_id !== player.id || !(data.player_uid > 0) || !Array.isArray(data.welfare?.injuries)) throw new Error("Invalid injury and happiness response");
        if (state.activePlayer?.id !== player.id) return false;
        playerWelfare = data;
        if (done) message = `${data.changed ? done : "Nothing to change."} ${welfareText(data.welfare)}`;
        return true;
      } catch (error) {
        message = `Unavailable: ${error.message}`;
        if (!quiet) showToast(error.message, "error");
        return false;
      } finally {
        playerWelfareRequest = null;
        renderPlayerWelfare(state.activePlayer?.id === player.id ? message : undefined);
      }
    }

    function readWelfare(player) { return requestWelfare("/api/player/welfare", "POST", { player_id: player.id }); }
    function loadPlayerWelfare(quiet) { return runPlayerWelfare(async player => [await readWelfare(player)], quiet); }

    const WELFARE_ACTIONS = {
      heal: { ask: "heal the injuries and restore the fitness of", done: "Healed. FM26 ends the injury when you continue to the next day." },
      clear_unhappiness: { ask: "end every open unhappiness event of", done: "Unhappiness events ended. FM26 updates happiness on the next day." },
    };
    const WELFARE_WARNING = "This is new and has not been checked in FM26 yet: use a save you can go back to.";

    async function applyPlayerWelfare(action) {
      const { ask, done } = WELFARE_ACTIONS[action];
      if (state.connected && state.activePlayer && typeof confirm === "function" && !confirm(`This will ${ask} ${state.activePlayer.name} now. ${WELFARE_WARNING} Continue?`)) return false;
      return runPlayerWelfare(async player => {
        const uid = (playerWelfare?.player_id === player.id ? playerWelfare : await readWelfare(player)).player_uid;
        return [await requestWelfare("/api/player/welfare", "PUT", { player_id: player.id, player_uid: uid, action, experimental: true }), done];
      });
    }

    async function applySquadWelfare(action) {
      const club = state.activeClub, status = document.getElementById("squad-tools-status");
      if (!state.connected || !(club?.club_id > 0)) { showToast("Attach to FM26 and select a club first", "error"); return false; }
      const { ask, done } = WELFARE_ACTIONS[action];
      if (typeof confirm === "function" && !confirm(`This will ${ask} every player in ${club.club_name}'s squad now. ${WELFARE_WARNING} Continue?`)) return false;
      try {
        const data = await requestWelfare("/api/club/welfare", "POST", { club_id: club.club_id, action, experimental: true });
        if (status) status.textContent = `${data.message}. ${done}`;
        showToast(data.message, "success");
        return true;
      } catch (error) {
        if (status) status.textContent = error.message;
        showToast(error.message, "error");
        return false;
      }
    }

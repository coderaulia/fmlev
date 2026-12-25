    // Prize selectors are raw GBP and belong to one successfully loaded competition/table.
    let prizeBaseline = null;
    let prizeNote = "";
    function prizeSelectors() {
      const read = id => String(document.getElementById(id)?.value ?? "").trim();
      const texts = ["prize-teams", "prize-first", "prize-last", "prize-tol"].map(read);
      const values = texts.map(Number);
      if (!texts[0] || !Number.isInteger(values[0]) || values[0] < 2 || values[0] > 64) throw new Error("Enter a team count from 2 to 64");
      for (const i of [1, 2]) if (!texts[i] || !Number.isInteger(values[i]) || values[i] < 1 || values[i] > 2147483647) throw new Error("Enter the first and last prize in raw GBP");
      if (values[2] > values[1]) throw new Error("Last prize must not exceed the first prize");
      if (!Number.isInteger(values[3]) || values[3] < 0 || values[3] > 1000000) throw new Error("Tolerance must be a whole GBP amount from 0 to 1,000,000");
      return { teams: values[0], first_prize: values[1], last_prize: values[2], tolerance: values[3] };
    }
    function prizeConfigured() { return ["prize-teams", "prize-first", "prize-last", "prize-tol"].some(id => String(document.getElementById(id)?.value ?? "").trim()); }
    function prizeFingerprint(body) { return JSON.stringify(body); }
    async function prizeRequest(prizes, selectors = prizeSelectors()) {
      const res = await fetch("/api/competition/prizes", { method: "POST", headers: { "Content-Type": "application/json" },
        body: JSON.stringify(prizes ? { ...selectors, prizes } : selectors) });
      const data = await readJson(res);
      if (!res.ok) throw new Error(data.message || "Prize request failed");
      if (!Array.isArray(data.prizes) || data.prizes.length !== selectors.teams || data.prizes.some(v => !Number.isInteger(v) || v < 0 || v > 2147483647)) throw new Error("Prize response has no valid table");
      return data;
    }
    function renderPrizeAvailability() {
      const input = document.getElementById("prize-list");
      const loaded = !!prizeBaseline && !!state.activeCompetition && prizeBaseline.id === state.activeCompetition.id;
      if (input) { input.disabled = !loaded; if (!loaded) input.value = ""; }
      const status = document.getElementById("prize-load-status");
      if (status) { status.innerText = loaded ? prizeLoadedText() : prizeNote || "Press Load from game in the bottom bar to read the prize table."; status.classList.remove("is-error"); }
      const search = document.getElementById("prize-search");
      if (search && prizeNote) search.open = true;
      renderPrizeGrid();
    }
    // FM26 stores base amounts and multiplies them by the league's growth factor on the Rules page.
    function prizeLoadedText() {
      const factor = prizeBaseline.native?.display_factor;
      const text = "Change an amount and press Save. You can type 1.5m or 750k.";
      return !factor || factor === 1 ? text : `${text} FM26 shows amounts x${factor.toFixed(3)} on the Rules page, because the league has grown.`;
    }
    function fillPrizeSelectors(selectors) {
      for (const [id, field] of [["prize-teams", "teams"], ["prize-first", "first_prize"], ["prize-last", "last_prize"], ["prize-tol", "tolerance"]]) {
        const input = document.getElementById(id); if (input) input.value = selectors[field];
      }
    }
    function acceptPrizeTable(id, selectors, data, native = null) {
      prizeBaseline = { id, selectors: { ...selectors }, prizes: [...data.prizes], native };
      const input = document.getElementById("prize-list");
      if (input) input.value = data.prizes.join("\n");
      renderPrizeAvailability();
    }
    async function loadPrizeTable() {
      const id = state.activeCompetition?.id;
      if (!id) throw new Error("Select a competition first");
      const selectors = prizeSelectors(), signature = prizeFingerprint(selectors);
      const data = await prizeRequest(undefined, selectors);
      if (state.activeCompetition?.id !== id || signature !== prizeFingerprint(prizeSelectors())) throw new Error("Competition or table criteria changed while loading");
      acceptPrizeTable(id, selectors, data);
      return true;
    }
    // One amount per line or spaced; each may be written as 1500000, 1,500,000, £1.5m or 750k.
    function parsePrizes(text, count) {
      const parts = text.trim().split(/\s+/).filter(Boolean);
      const amounts = parts.map((part, i) => {
        const value = parseAmount(part.replace(/[,;]$/, ""));
        if (!(value <= 2000000000)) throw new Error(`Position ${i + 1}: "${part}" is not an amount from 0 to 2,000,000,000`);
        return value;
      });
      if (amounts.length !== count) {
        const gap = Math.abs(amounts.length - count);
        throw new Error(`You entered ${amounts.length} amounts, but this league pays ${count} positions: ${amounts.length > count ? "remove" : "add"} ${gap}`);
      }
      return amounts;
    }
    // The rows are a view of the list below them, so typing, pasting and the x2 buttons share one Save path.
    function prizeOnRules(amount) {
      const factor = prizeBaseline?.native?.display_factor;
      return Number.isFinite(amount) ? `£${Math.round(amount * (factor || 1)).toLocaleString("en-GB")}` : "Check amount";
    }
    function renderPrizeGrid() {
      const grid = document.getElementById("prize-grid"), tools = document.getElementById("prize-tools");
      const text = document.getElementById("prize-list")?.value || "";
      if (tools) tools.hidden = !prizeBaseline;
      if (!grid) return;
      if (!prizeBaseline) { grid.innerHTML = ""; return; }
      const parts = text.trim().split(/\s+/).filter(Boolean);
      grid.innerHTML = `<div class="prize-row prize-head"><span>Pos</span><span>Amount (£)</span><span>Rules page shows</span></div>` + prizeBaseline.prizes.map((_, i) => {
        const amount = parseAmount(parts[i]);
        const shown = Number.isFinite(amount) ? amount.toLocaleString("en-GB") : "";
        return `<label class="prize-row"><span>${i + 1}</span><input class="form-control" inputmode="decimal" autocomplete="off" aria-label="Prize for position ${i + 1}" value="${shown}" oninput="editPrizeRow()" onblur="tidyAmount(this)"><output>${prizeOnRules(amount)}</output></label>`;
      }).join("");
      prizeListStatus();
    }
    function prizeListStatus() {
      const status = document.getElementById("prize-load-status");
      if (!status || !prizeBaseline) return;
      try { parsePrizes(document.getElementById("prize-list")?.value || "", prizeBaseline.prizes.length); status.innerText = prizeLoadedText(); status.classList.remove("is-error"); }
      catch (error) { status.innerText = `${error.message}.`; status.classList.add("is-error"); }
    }
    function editPrizeRow() {
      const rows = [...document.querySelectorAll("#prize-grid label.prize-row")];
      const inputs = rows.map(row => row.querySelector("input"));
      document.getElementById("prize-list").value = inputs.map(input => input.value.replace(/\s+/g, "") || "?").join("\n");
      rows.forEach((row, i) => {
        const amount = parseAmount(inputs[i].value);
        row.querySelector("output").textContent = prizeOnRules(amount);
        inputs[i].classList.toggle("field-missing", !(amount <= 2000000000));
      });
      prizeListStatus();
      SaveBar.markDirty("competition");
    }
    function editPrizeList() { renderPrizeGrid(); SaveBar.markDirty("competition"); }
    function setPrizeList(amounts) {
      document.getElementById("prize-list").value = amounts.join("\n");
      editPrizeList();
    }
    function pastePrizes(event) {
      const text = event.clipboardData?.getData("text") || "";
      if (!prizeBaseline || text.trim().split(/\s+/).length < 2) return;
      event.preventDefault();
      document.getElementById("prize-list").value = text.trim();
      editPrizeList();
    }
    function scalePrizes(factor) {
      try { setPrizeList(parsePrizes(document.getElementById("prize-list").value, prizeBaseline.prizes.length).map(v => Math.min(2000000000, Math.round(v * factor)))); }
      catch (error) { showToast(error.message, "warning"); }
    }
    function prizeChanges() {
      if (!prizeBaseline || !state.activeCompetition || prizeBaseline.id !== state.activeCompetition.id) return [];
      const input = document.getElementById("prize-list");
      const raw = input?.value || "";
      try { if (parsePrizes(raw, prizeBaseline.prizes.length).every((v, i) => v === prizeBaseline.prizes[i])) return []; }
      catch (_) { /* an invalid list is a pending change; Save explains what is wrong */ }
      return [{ label: "Prize table (raw GBP)", from: prizeBaseline.prizes.join(", "), to: raw.trim() }];
    }
    async function savePrizeTable() {
      const id = state.activeCompetition?.id;
      if (!prizeBaseline || !id || prizeBaseline.id !== id) throw new Error("Load this competition prize table before editing");
      if (prizeBaseline.native) return saveNativePrizeTable(id);
      const selectors = prizeSelectors(), signature = prizeFingerprint(selectors);
      if (signature !== prizeFingerprint(prizeBaseline.selectors)) throw new Error("Prize criteria changed. Load the matching table again before Save.");
      const input = document.getElementById("prize-list"), text = input.value;
      const amounts = parsePrizes(text, selectors.teams);
      if (amounts[0] <= 0 || amounts.at(-1) <= 0 || amounts.at(-1) > amounts[0]) throw new Error("First and last prizes must stay positive, with last no greater than first, so the table can be matched again");
      const data = await prizeRequest(amounts, selectors);
      if (state.activeCompetition?.id !== id) return false;
      const next = { ...selectors, first_prize: data.prizes[0], last_prize: data.prizes.at(-1) };
      prizeBaseline = { id, selectors: next, prizes: [...data.prizes] };
      if (signature === prizeFingerprint(prizeSelectors())) {
        const first = document.getElementById("prize-first"), last = document.getElementById("prize-last");
        if (first) first.value = next.first_prize;
        if (last) last.value = next.last_prize;
      }
      if (input.value === text) input.value = data.prizes.join("\n");
      return prizeChanges().length === 0;
    }
    async function saveNativePrizeTable(id) {
      const { native, prizes } = prizeBaseline;
      const input = document.getElementById("prize-list"), text = input.value;
      const amounts = parsePrizes(text, prizes.length);
      const { comp_index, comp_uid, stage_index } = native;
      const res = await fetch("/api/competition/prizes/native/update", { method: "POST", headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ comp_index, comp_uid, stage_index, prizes: amounts, experimental: true }) });
      const data = await readJson(res);
      if (!res.ok) throw new Error(data.message || "Prize save failed");
      const written = data.table?.amounts;
      if (!Array.isArray(written) || written.length !== amounts.length) throw new Error("Prize response has no valid table");
      if (state.activeCompetition?.id !== id) return false;
      const draft = input.value, selectors = nativeSelectors(written);
      acceptPrizeTable(id, selectors, { prizes: written }, native);
      fillPrizeSelectors(selectors);
      if (draft !== text) input.value = draft;
      return prizeChanges().length === 0;
    }
    function nativeSelectors(amounts) { return { teams: amounts.length, first_prize: amounts[0], last_prize: amounts.at(-1), tolerance: 0 }; }
    function competitionPageChanges() {
      const changes = [...competitionFieldChanges(), ...prizeChanges()];
      for (const action of pendingActions.get(`competition:${state.activeCompetition?.id}`) || []) changes.push({ label: action.label });
      return changes;
    }
    // Leagues with a native stage chain are read directly by identity: typed values are not used at all.
    // Otherwise returns the reason, and the typed criteria drive a value search.
    async function nativePrizeTable(id) {
      const uid = competitionUid(id);
      if (!state.connected || !uid) return { reason: "the competition's unique id is unknown" };
      try {
        const res = await fetch("/api/competition/prizes/native", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ comp_index: id, comp_uid: uid }) });
        const data = await readJson(res), table = data.tables?.[0], amounts = table?.amounts;
        if (!res.ok) return { reason: data.message || `request failed (${res.status})` };
        if (!Array.isArray(amounts) || amounts.length < 2 || amounts.some(v => !Number.isInteger(v) || v < 0)) return { reason: "the native table is not valid" };
        return { amounts, native: { comp_index: id, comp_uid: uid, stage_index: table.stage_index, display_factor: table.display_factor } };
      } catch (error) { return { reason: error.message }; }
    }
    async function loadCompetitionPage() {
      const id = state.activeCompetition?.id;
      if (!id) throw new Error("Select a competition first");
      const epoch = ++competitionReadEpoch;
      const res = await fetch(state.connected ? "/api/competition/native" : "/api/context/select", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ competition_id: id }) });
      const data = await readJson(res), comp = data.competition || data.active_competition;
      if (!res.ok) throw new Error(data.message || "Competition load failed");
      rememberCompetitionUid(id, data.unique_id);
      const table = await nativePrizeTable(id);
      const typed = !table.native && prizeConfigured() ? prizeSelectors() : null;
      let prizes = null;
      if (typed) {
        try { prizes = await prizeRequest(undefined, typed); }
        catch (error) { throw new Error(`${error.message} (direct read unavailable: ${table.reason})`); }
      }
      if (state.activeCompetition?.id !== id || comp?.id !== id || epoch !== competitionReadEpoch) throw new Error("Competition changed while loading");
      if (typed && prizeFingerprint(typed) !== prizeFingerprint(prizeSelectors())) throw new Error("Prize criteria changed while loading");
      competitionBaseline = { ...comp }; nativeCompetitionSyncedId = id;
      state.competitionDirty = false;
      pendingActions.delete(`competition:${id}`);
      prizeNote = "";
      if (table.native) {
        const selectors = nativeSelectors(table.amounts);
        acceptPrizeTable(id, selectors, { prizes: table.amounts }, table.native);
        fillPrizeSelectors(selectors);
      } else if (typed) acceptPrizeTable(id, typed, prizes);
      else { prizeBaseline = null; prizeNote = `Prize table not loaded: ${table.reason}. Enter the criteria to search by value.`; }
      displayCompetition(comp);
      return true;
    }
    async function discardCompetitionPage() {
      // Discard uses loaded baselines, so changing lookup criteria cannot block reverting edits.
      if (competitionBaseline?.id !== state.activeCompetition?.id) return loadCompetitionPage();
      state.activeCompetition.reputation = competitionBaseline.reputation;
      state.competitionDirty = false;
      pendingActions.delete(`competition:${state.activeCompetition.id}`);
      renderCompetitionValues();
      if (prizeBaseline?.id === state.activeCompetition.id) {
        const s = prizeBaseline.selectors;
        fillPrizeSelectors(s);
        acceptPrizeTable(state.activeCompetition.id, s, { prizes: prizeBaseline.prizes }, prizeBaseline.native);
      }
      return true;
    }
    async function saveCompetitionPage() {
      const id = state.activeCompetition?.id;
      if (!id) return false;
      const queued = [...(pendingActions.get(`competition:${id}`) || [])];
      const prizeDraft = document.getElementById("prize-list")?.value;
      if (competitionFieldChanges().length && !await writeCompetitionChanges()) return false;
      if (state.activeCompetition?.id !== id || competitionFieldChanges().length) return false;
      if (document.getElementById("prize-list")?.value !== prizeDraft) return false;
      // No reputation update is sent merely because the prize textarea changed.
      state.competitionDirty = false;
      if (prizeChanges().length && !await savePrizeTable()) return false;
      if (state.activeCompetition?.id !== id || competitionFieldChanges().length || prizeChanges().length) return false;
      const queue = pendingActions.get(`competition:${id}`) || [];
      if (queued.length !== queue.length || queued.some((action, i) => action !== queue[i])) return false;
      return saveCompetitionToGame();
    }
    SaveBar.register("competition", { load: loadCompetitionPage, discard: discardCompetitionPage, save: saveCompetitionPage, changes: competitionPageChanges });

    let playerPromiseRead = null;
    let playerPromiseBusy = false;

    function renderPlayerPromise(message) {
      const input = document.getElementById("player-promise-end");
      const button = document.getElementById("player-promise-apply");
      const status = document.getElementById("player-promise-status");
      const current = playerPromiseRead?.player_id === state.activePlayer?.id ? playerPromiseRead.promise : null;
      const enabled = state.connected && !!current && !playerPromiseBusy;
      if (input) { input.disabled = !enabled; input.value = dobToInput(current?.end); }
      if (button) button.disabled = !enabled;
      if (status) status.innerText = message || (current
        ? `${current.title}. Current deadline ${dobToInput(current.end)}.`
        : "Read the selected player's active promise.");
    }

    function clearPlayerPromise() {
      playerPromiseRead = null;
      renderPlayerPromise();
    }

    async function requestPlayerPromise(method, body) {
      const res = await fetch("/api/player/promises", {
        method, headers: { "Content-Type": "application/json" }, body: JSON.stringify(body)
      });
      const data = await readJson(res);
      if (!res.ok) throw new Error(data.message || "Active promise request failed");
      return data;
    }

    async function loadPlayerPromise() {
      const player = state.activePlayer;
      if (!state.connected || !player?.id || playerPromiseBusy) return false;
      playerPromiseBusy = true;
      clearPlayerPromise();
      let message = "Reading active promises…";
      renderPlayerPromise(message);
      try {
        const data = await requestPlayerPromise("POST", { player_id: player.id });
        if (!state.connected || state.activePlayer !== player) return false;
        if (data.player_id !== player.id || !(data.player_uid > 0) || !Array.isArray(data.promises)) {
          throw new Error("Invalid promise response");
        }
        if (data.promises.length === 1) {
          playerPromiseRead = { ...data, promise: data.promises[0] };
          message = undefined;
        } else {
          message = data.promises.length ? "More than one active promise matched. Editing is unavailable."
            : "No supported active loan-move promise matched this player.";
        }
        return true;
      } catch (error) {
        message = error.message;
        return false;
      } finally {
        playerPromiseBusy = false;
        renderPlayerPromise(state.activePlayer === player ? message : undefined);
      }
    }

    async function extendPlayerPromise() {
      const current = playerPromiseRead;
      const player = state.activePlayer;
      if (!state.connected || !current || current.player_id !== player?.id || playerPromiseBusy) return false;
      const value = document.getElementById("player-promise-end")?.value;
      const end = isoToYearDay(value);
      const promise = current.promise;
      if (!end || value <= dobToInput(promise.end)) {
        showToast("Choose a date after the current deadline.", "warning");
        return false;
      }
      if (typeof confirm === "function" && !confirm(`Extend ${player.name}'s promise to ${value}?`)) return false;
      playerPromiseBusy = true;
      clearPlayerPromise();
      let message;
      try {
        const changed = await requestPlayerPromise("PUT", {
          player_id: current.player_id, player_uid: current.player_uid, address: promise.address,
          manager_id: promise.manager_id, start: promise.start, expected_end: promise.end, end
        });
        message = `Deadline set to ${dobToInput(changed.end)}. Reopen Promises after FM26 advances.`;
        return true;
      } catch (error) {
        message = error.message;
        return false;
      } finally {
        playerPromiseBusy = false;
        renderPlayerPromise(state.activePlayer === player ? message : undefined);
      }
    }

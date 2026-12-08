<script lang="ts">
  /**
   * MCP 頁：讀／寫 `~/.pi/agent/mcp.json`。
   *
   * 兩個開關的差別（`docs/mcp.md`）：
   * - `enabled`：連不連。關掉＝pi 根本不去啟這個 server。
   * - `hidden`：連得上，但不把它的工具放進模型看到的清單（exposure: "hidden"）。
   *   想省 context window 又不想斷線就關這個。
   */
  import { capabilities, type McpServerInfo } from "$lib/capabilities.svelte.js";
  import { toasts } from "$lib/toast.svelte.js";
  import { Button } from "$lib/components/ui/button/index.js";
  import Toggle from "$lib/components/app/capabilities/Toggle.svelte";
  import Plus from "@lucide/svelte/icons/plus";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import Loader from "@lucide/svelte/icons/loader-circle";
  import EyeOff from "@lucide/svelte/icons/eye-off";

  let { workspace }: { workspace: string | null } = $props();

  let formOpen = $state(false);
  let saving = $state(false);
  let form = $state({
    name: "",
    transport: "stdio" as "stdio" | "http",
    command: "",
    args: "",
    url: "",
    env: "",
    headers: "",
  });

  /** `KEY=value` 一行一條 → 物件（空行略過） */
  function parsePairs(text: string): Record<string, string> {
    const out: Record<string, string> = {};
    for (const line of text.split("\n")) {
      const trimmed = line.trim();
      if (!trimmed || !trimmed.includes("=")) continue;
      const index = trimmed.indexOf("=");
      out[trimmed.slice(0, index).trim()] = trimmed.slice(index + 1).trim();
    }
    return out;
  }

  function openForm(): void {
    formOpen = true;
    form = { name: "", transport: "stdio", command: "", args: "", url: "", env: "", headers: "" };
  }

  async function save(): Promise<void> {
    if (!form.name.trim()) {
      toasts.show("伺服器名稱不能空白", "error");
      return;
    }
    if (form.transport === "stdio" && !form.command.trim()) {
      toasts.show("stdio 要填啟動指令", "error");
      return;
    }
    if (form.transport === "http" && !form.url.trim()) {
      toasts.show("http 要填 URL", "error");
      return;
    }
    saving = true;
    try {
      const env = parsePairs(form.env);
      const headers = parsePairs(form.headers);
      await capabilities.saveMcpServer(
        {
          name: form.name.trim(),
          transport: form.transport,
          command: form.transport === "stdio" ? form.command.trim() : undefined,
          args:
            form.transport === "stdio"
              ? form.args
                  .split("\n")
                  .map((line) => line.trim())
                  .filter(Boolean)
              : undefined,
          url: form.transport === "http" ? form.url.trim() : undefined,
          env: Object.keys(env).length ? env : undefined,
          headers: Object.keys(headers).length ? headers : undefined,
        },
        workspace,
      );
      formOpen = false;
    } catch (e) {
      toasts.show(e instanceof Error ? e.message : String(e), "error");
    } finally {
      saving = false;
    }
  }

  async function remove(server: McpServerInfo): Promise<void> {
    if (!confirm(`刪掉 MCP 伺服器「${server.name}」？mcp.json 裡的這一段會直接消失。`)) return;
    try {
      await capabilities.deleteMcpServer(server.name, workspace);
    } catch (e) {
      toasts.show(e instanceof Error ? e.message : String(e), "error");
    }
  }

  async function setHidden(server: McpServerInfo, hidden: boolean): Promise<void> {
    await capabilities.setMcpHidden(server.name, hidden, workspace);
  }
</script>

<div class="flex flex-col gap-3 p-4">
  <div class="flex items-center justify-between gap-2">
    <p class="min-w-0 flex-1 text-[11px] text-muted-foreground">
      工具太多會吃 context；「藏起來」＝連得上但不給模型看到工具
    </p>
    {#if !formOpen}
      <Button size="xs" variant="outline" onclick={openForm}>
        <Plus class="size-3" />
        新增
      </Button>
    {/if}
  </div>

  {#if formOpen}
    <div class="rounded-lg border border-border/60 bg-muted/30 p-3">
      <div class="grid grid-cols-2 gap-2">
        <label class="flex flex-col gap-1">
          <span class="text-[10px] text-muted-foreground">名稱</span>
          <input
            class="h-7 rounded-md border border-border bg-background px-2 text-[11px] outline-none focus:border-ring"
            placeholder="context7"
            bind:value={form.name}
          />
        </label>
        <label class="flex flex-col gap-1">
          <span class="text-[10px] text-muted-foreground">類型</span>
          <select
            class="h-7 rounded-md border border-border bg-background px-2 text-[11px] outline-none focus:border-ring"
            bind:value={form.transport}
          >
            <option value="stdio">stdio（本機指令）</option>
            <option value="http">http（遠端 URL）</option>
          </select>
        </label>

        {#if form.transport === "stdio"}
          <label class="col-span-2 flex flex-col gap-1">
            <span class="text-[10px] text-muted-foreground">指令</span>
            <input
              class="h-7 rounded-md border border-border bg-background px-2 font-mono text-[11px] outline-none focus:border-ring"
              placeholder="npx"
              bind:value={form.command}
            />
          </label>
          <label class="col-span-2 flex flex-col gap-1">
            <span class="text-[10px] text-muted-foreground">參數（一行一個）</span>
            <textarea
              class="min-h-14 rounded-md border border-border bg-background px-2 py-1 font-mono text-[11px] outline-none focus:border-ring"
              placeholder="-y&#10;@upstash/context7-mcp"
              bind:value={form.args}
            ></textarea>
          </label>
        {:else}
          <label class="col-span-2 flex flex-col gap-1">
            <span class="text-[10px] text-muted-foreground">URL</span>
            <input
              class="h-7 rounded-md border border-border bg-background px-2 font-mono text-[11px] outline-none focus:border-ring"
              placeholder="https://mcp.example.com/mcp"
              bind:value={form.url}
            />
          </label>
        {/if}

        <label class="flex flex-col gap-1">
          <span class="text-[10px] text-muted-foreground">環境變數（KEY=value）</span>
          <textarea
            class="min-h-12 rounded-md border border-border bg-background px-2 py-1 font-mono text-[10px] outline-none focus:border-ring"
            placeholder="API_KEY=xxx"
            bind:value={form.env}
          ></textarea>
        </label>
        <label class="flex flex-col gap-1">
          <span class="text-[10px] text-muted-foreground">Headers（KEY=value）</span>
          <textarea
            class="min-h-12 rounded-md border border-border bg-background px-2 py-1 font-mono text-[10px] outline-none focus:border-ring"
            placeholder="Authorization=Bearer xxx"
            bind:value={form.headers}
          ></textarea>
        </label>
      </div>

      <div class="mt-3 flex items-center justify-end gap-2">
        <Button size="xs" variant="ghost" onclick={() => (formOpen = false)}>取消</Button>
        <Button size="xs" disabled={saving} onclick={() => void save()}>
          {#if saving}<Loader class="size-3 animate-spin" />{/if}
          存檔
        </Button>
      </div>
    </div>
  {/if}

  {#if capabilities.mcpServers.length === 0}
    <p class="px-1 py-4 text-center text-[11px] text-muted-foreground">
      還沒有設定任何 MCP 伺服器
    </p>
  {:else}
    <ul class="flex flex-col gap-1">
      {#each capabilities.mcpServers as server (server.name)}
        <li class="flex items-start gap-2 rounded-md border border-border/60 px-2.5 py-2">
          <div class="min-w-0 flex-1">
            <div class="flex items-center gap-1.5">
              <span class="truncate text-[12px] font-medium">{server.name}</span>
              <span class="rounded bg-muted px-1 text-[9px] text-muted-foreground">
                {server.url ? "http" : "stdio"}
              </span>
              {#if server.hidden}
                <span class="flex items-center gap-0.5 text-[9px] text-muted-foreground">
                  <EyeOff class="size-2.5" />
                  藏起來
                </span>
              {/if}
            </div>
            <div class="truncate font-mono text-[10px] text-muted-foreground">
              {server.url || `${server.command} ${server.args.join(" ")}`.trim()}
            </div>
            {#if server.description}
              <p class="line-clamp-1 text-[10px] text-muted-foreground">{server.description}</p>
            {/if}
          </div>
          <div class="flex shrink-0 items-center gap-2">
            <div class="flex flex-col items-center gap-0.5">
              <Toggle
                checked={server.enabled}
                title="連不連這台"
                onchange={(next) => void capabilities.setMcpEnabled(server.name, next, workspace)}
              />
              <span class="text-[8px] text-muted-foreground">連線</span>
            </div>
            <div class="flex flex-col items-center gap-0.5">
              <Toggle
                checked={!server.hidden}
                title="工具要不要給模型看到"
                onchange={(next) => void setHidden(server, !next)}
              />
              <span class="text-[8px] text-muted-foreground">露工具</span>
            </div>
            <Button size="icon-xs" variant="ghost" title="刪除" onclick={() => void remove(server)}>
              <Trash2 class="size-3" />
            </Button>
          </div>
        </li>
      {/each}
    </ul>
  {/if}

  {#if capabilities.paths}
    <p class="truncate font-mono text-[10px] text-muted-foreground">
      設定檔：{capabilities.paths.mcp}
    </p>
  {/if}
</div>

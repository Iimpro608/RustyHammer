# Working with Rusty Hammer through MCP

The included `wfedit-mcp.exe` bridge connects a local Model Context Protocol client to the editor window. The editor supplies the tool list for its current build. The client starts the bridge over standard input and output.

## Connect

1. Open a map in Rusty Hammer. For your first session, work on a copy.
2. Open **Settings → General** and turn on **Let an assistant work with the map**.
3. Click **Copy the assistant setup**. This copies the path to the bridge on your computer.
4. In the client, add the copied configuration to your existing MCP servers. If the client asks for separate fields, select **stdio**, set the command to the full path to `wfedit-mcp.exe` from the copied setup and leave arguments empty.
5. Refresh the client's tools. Ask it to call `status` and confirm the open map before making edits.

If your client uses an `mcpServers` JSON object, the entry looks like this. Replace the example path with the one copied from your editor.

```json
{
  "mcpServers": {
    "rusty-hammer": {
      "command": "C:\\Users\\YOUR_NAME\\AppData\\Local\\RustyHammer\\assist-bridge\\wfedit-mcp.exe",
      "args": []
    }
  }
}
```

The bridge discovers the editor through a per-user file and connects over the loopback interface. Leave the editor running. There is no fixed port to configure. The editor shows when a client is connected.

## Try a small edit

Select a doorway in the editor, then try these requests in order.

1. *Show the selection from both sides. Tell me which objects are in the opening. Leave the map unchanged.*
2. *Add two lamps above this doorway in one undo step. Keep the walls and door mechanism unchanged.*
3. *Show the doorway again and check for overlaps. Wait for me to review the result before saving.*

For scripted clients, inspect `get_selection` and `get_region`, then use `render_view` or `inspect_object`. Start a named group with `batch_begin`, apply the changes and finish with `batch_end`. Review the result in the editor. Use Undo or `undo_batch` to revert the group. Check the current tool schemas with `tools/list` before constructing requests.

## Access and troubleshooting

- Enable access only for a client you trust. It can read map data and change the open document. A remote model provider may receive information from your client.
- Turn off access in **Settings → General** or close the editor to end the connection. Keep the local `assist.json` file private.
- If the tool list is empty, check that the map is open, the editor has access enabled and the bridge sits next to the editor in the extracted package. Copy the configuration again after moving to another Windows account.
- If several windows are open, verify the active map with `status`. The first window to enable access owns the connection. Disable it there before switching windows.

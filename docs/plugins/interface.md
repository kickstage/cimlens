# A user interface of its own

Most plugins need none: CIMlens shows a form for an entry's parameters and shows what the entry returns. A plugin brings an interface of its own when that is not enough. It can add:

- **a dialog** for one of its entries, in place of the form CIMlens would show;
- **a section on the page of an object**, after what the model says about it.

The interface is a module written with React. Its default export is an `Extension`:

```tsx
import { useEffect, useState } from "react";
import { type Extension, type Host, type ObjectInfo } from "../plugin-kit";

function Referrers(props: { host: Host; object: ObjectInfo }) {
  const [said, setSaid] = useState<{ count: number } | null>(null);
  useEffect(() => {
    let live = true;
    setSaid(null);
    // Asked of the plugin's backend: `Plugin::call` with the method "referrers".
    props.host.call<{ count: number }>("referrers").then((answer) => live && setSaid(answer));
    return () => {
      live = false;
    };
  }, [props.host, props.object.id]);
  return <p className="text-muted-foreground">{said ? `${said.count} objects refer to this one.` : "Counting…"}</p>;
}

const extension: Extension = {
  // The id of the plugin it belongs to.
  plugin: "demo",
  panels: [{ title: "Demo: referrers", component: Referrers }],
};

export default extension;
```

The whole example, with a dialog as well, is [`app/examples/demo.tsx`](https://github.com/kickstage/cimlens/blob/main/app/examples/demo.tsx).

## Talking to the backend

The interface asks its backend through `host.call(method, payload)`. On the Rust side that is `Plugin::call`; what methods there are and what goes in and out is between the two:

```rust
fn call(&self, cx: &Context, method: &str, _payload: Value) -> Result<Value, String> {
    match method {
        "referrers" => {
            let id = cx.selected.as_deref().ok_or("no object on show")?;
            Ok(json!({ "count": cx.model.incoming(id).len() }))
        }
        other => Err(format!("Demo has no method {other}")),
    }
}
```

## Panels

A panel is drawn on the page of every object, or of those its `when` says yes to:

```ts
panels: [{ title: "Curve", when: (object) => object.class === "CurveData", component: Curve }]
```

Its component is given the `host`, the `object` on show (`id`, `label`, `class`) and `edits`, a number that counts the changes made to the model, to ask again by. A panel without a `title` draws its own heading and can leave the page as it is where it has nothing to say.

## Dialogs

`dialogs` maps the id of an entry to a component. When the user picks that entry, the component is shown in place of the form:

```tsx
function Rename(props: { host: Host; object: ObjectInfo | null }) {
  const [name, setName] = useState(props.object?.label ?? "");
  const go = () => props.host.run("rename", { name }).then(props.host.close);
  return (
    <Dialog title="Rename" size="form" onClose={props.host.close} dismiss="Cancel" primary={<Button onClick={go}>Rename</Button>}>
      <DialogForm>
        <Label htmlFor="new-name">Name</Label>
        <Input id="new-name" value={name} onChange={(e) => setName(e.currentTarget.value)} />
      </DialogForm>
    </Dialog>
  );
}

const extension: Extension = { plugin: "demo", dialogs: { rename: Rename } };
```

`host.run(id, values)` runs the entry with the values its parameters ask for, exactly as the form would have.

## What the host offers

| Method | Does |
| --- | --- |
| `call(method, payload)` | puts a question to the plugin's backend |
| `run(id, values)` | runs one of the plugin's entries |
| `goTo(id)` | shows the object with that identifier |
| `close()` | closes the dialog the component is in |
| `define(iri)` | shows what the standard says about a class or attribute |
| `save(file, text)` | asks where to keep a file and writes the text there |
| `model()` | a number that changes whenever another model is loaded or the loaded one changes shape; what was asked for one is stale for the next |

## Controls

A plugin's module has no stylesheet of its own. It is drawn with the window's controls, which the kit hands out: `Dialog`, `DialogBody`, `DialogForm`, `DialogError`, `Button`, `Input`, `Textarea`, `Label`, `Checkbox`, `NativeSelect`, `NativeSelectOption` and `Hint`. The window's Tailwind classes apply to what the plugin draws.

## Building it

The module is built with the kit's Vite plugin, which leaves React out: what the module imports from `react` is taken from the window it is loaded into.

```ts
// vite.config.ts
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import cimlensPlugin from "../plugin-kit/vite.js";

export default defineConfig({
  plugins: [react(), cimlensPlugin({ entry: "examples/demo.tsx", outDir: "../target/plugin-demo/ui" })],
});
```

The result is one file, `ui/index.js`, which the package names in `plugin.json`:

```json
{ "backend": "plugin.wasm", "ui": "ui/index.js" }
```

The kit lives in [`app/plugin-kit`](https://github.com/kickstage/cimlens/tree/main/app/plugin-kit) and is not published as a package yet, so for now an interface is built from inside the `app` folder of a CIMlens checkout. [`examples/plugin-demo/pack.sh`](https://github.com/kickstage/cimlens/blob/main/examples/plugin-demo/pack.sh) does the whole thing for the example: backend, interface and package.

## Trust

The backend of an installed plugin runs in a sandbox. Its interface does not: it is code that runs in the window and can do whatever the window can, with any model the user opens. CIMlens says so when such a plugin is installed. Bring an interface only where a form will not do.

## In a build of your own

A build of CIMlens that compiles plugins in starts the window with their extensions, from an entry of its own:

```ts
import { start } from "./lib";
import demo from "../examples/demo";

start({ extensions: [demo] });
```

The example can be tried this way: the `demo` feature of the application compiles the example plugin in, and `VITE_CIMLENS_DEMO` adds its interface.

```sh
cd app
VITE_CIMLENS_DEMO=1 pnpm tauri dev --features demo
```

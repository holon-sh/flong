# typ for Node.js

```bash
npm install @holon-sh/typr
```

```js
import { readFileSync } from "node:fs";
import { run } from "@holon-sh/typr";

const outcome = run(readFileSync("examples/generate.json", "utf8"));
```

`run` takes a request and returns typ's stdout as `{ kind: "answered", answer }` when typ exits 0 or `{ kind: "refused", reason }` when it exits 1, and throws when typ fails.

import { renderToStaticMarkup } from "react-dom/server";

import { App } from "./src/main";
import * as meters from "./src/quota";

export const frame = renderToStaticMarkup(<App meters={meters} />);

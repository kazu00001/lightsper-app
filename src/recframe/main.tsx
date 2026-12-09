import { mount } from "../shared/bootstrap";
import "./frame.css";
import { ClickRings } from "./Clicks";
import { Frame } from "./Frame";
import { pageView } from "./rings";

// `recframe.html` is the recording frame; `recframe.html?clicks=1` is the
// optional click-ring overlay (its own window, only while that option is on).
mount(pageView(window.location.search) === "clicks" ? <ClickRings /> : <Frame />, { transparent: true });

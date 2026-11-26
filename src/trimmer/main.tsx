import { mount } from "../shared/bootstrap";
import "./trimmer.css";
import { Trimmer } from "./Trimmer";

// trimmer.html?id=<id>&path=<url-encoded absolute path>
const params = new URLSearchParams(window.location.search);

mount(<Trimmer path={params.get("path") ?? ""} />, { transparent: false });

// Tray menu window (prewarmed hidden by tray.rs, shown on icon click).
import { mount } from "../shared/bootstrap";
import { TrayMenu } from "./TrayMenu";
import "./tray.css";

mount(<TrayMenu />, { transparent: true, allowBackground: true });

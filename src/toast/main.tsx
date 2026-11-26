// Toast window (prewarmed, never focused, click-through; see toast.rs).
import { mount } from "../shared/bootstrap";
import { Toast } from "./Toast";
import "./toast.css";

mount(<Toast />, { transparent: true });

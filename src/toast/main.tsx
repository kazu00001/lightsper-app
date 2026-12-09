// Toast window (prewarmed, never focused, click-through; see toast.rs).
import { mount } from "../shared/bootstrap";
import { Toast } from "./Toast";
import "./toast.css";

// Ready is reported by <Toast /> once its event listener exists (see toast.rs).
mount(<Toast />, { transparent: true, autoReady: false });

import { CaretRight, ChatCircleText } from "@phosphor-icons/react";
import { Link } from "@tanstack/react-router";

/** The way to /report, a line in Help. */
export const Report = () => <Link to="/report"><ChatCircleText size={22} aria-hidden /><b>Report a problem or idea</b><CaretRight size={18} aria-hidden /></Link>;

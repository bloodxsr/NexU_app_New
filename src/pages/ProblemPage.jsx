import { useRef } from 'react';
import './Page.css';
import useIcebergEntry from './useIcebergEntry';

const FRAGMENTED_POINTS = [
    {
        title: 'Communication Fragmentation',
        text: 'Notices, chats, events, and classroom updates are split across too many unrelated tools.',
        label: 'Communication',
    },
    {
        title: 'Missed Academic Signals',
        text: 'Deadlines, attendance warnings, and updates are often seen too late due to noisy channels.',
        label: 'Academics',
    },
    {
        title: 'Operational Overhead',
        text: 'Students and faculty spend more time coordinating systems than focusing on academics.',
        label: 'Workflow',
    },
];

const IMPACT_POINTS = [
    {
        value: '4+',
        label: 'Platforms students track daily',
    },
    {
        value: '2x',
        label: 'Announcement miss risk in noisy channels',
    },
    {
        value: '0',
        label: 'Unified source of truth in most campuses',
    },
];

const COST_POINTS = [
    'Reduced student clarity and increased stress',
    'Lower visibility for faculty announcements',
    'Inconsistent access to critical opportunities',
    'Weaker campus-wide alignment and accountability',
];

export default function ProblemPage() {
    const rootRef = useRef(null);
    useIcebergEntry(rootRef);

    return (
        <div className="split-page-wrapper split-page-wrapper--ice" ref={rootRef}>
            <div className="split-page-left">
                <div className="split-number">01</div>
            </div>
            <div className="split-page-middle">
                <h1 className="split-title">The Problem</h1>
                <p>
                    Campus communication and academic workflow are still fragmented across disconnected tools.
                    Students and faculty lose context every time they move between systems.
                </p>
                <h2>What Breaks</h2>
                <ul className="feature-list">
                    {FRAGMENTED_POINTS.map((item) => (
                        <li key={item.title}>
                            <strong>{item.title}:</strong> {item.text}
                        </li>
                    ))}
                </ul>
                <h2>Impact</h2>
                <ul className="feature-list">
                    {IMPACT_POINTS.map((point) => (
                        <li key={point.label}>
                            <strong>{point.value}</strong> {point.label}
                        </li>
                    ))}
                    {COST_POINTS.map((point) => (
                        <li key={point}>{point}</li>
                    ))}
                </ul>
            </div>
            <div className="split-page-right split-page-right--problem">
                <div className="right-top-text">Campus Fragmentation</div>
                <div className="right-bottom-text">One source of truth is missing. Signals are split, delayed, and lost.</div>
            </div>
        </div>
    );
}

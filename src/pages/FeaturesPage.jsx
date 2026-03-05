import { useRef } from 'react';
import './Page.css';
import useIcebergEntry from './useIcebergEntry';

const CORE_FEATURES = [
    {
        title: 'Real-Time Attendance',
        summary: 'Stay on top of your class presence with automated tracking and seamless absence management.',
        points: [
            'Automated Tracking: Monitor your presence across all enrolled classes instantly.',
            'Threshold Alerts: Never lose track of your attendance percentage and stay ahead of minimum requirements.',
            'Leave Management: Seamlessly apply for medical or formal leaves directly within the app.',
        ],
    },
    {
        title: 'Assignments & Scheduling',
        summary: 'A unified hub to discover, track, and submit all your coursework while managing your live daily academic schedule.',
        points: [
            'Centralized Hub: Discover, track, and submit all your coursework in one place.',
            'Deadline Reminders: Automated push notifications before due dates.',
            'Beautifully Organized: Your daily academic schedule presented clearly with live room allocations.',
        ],
    },
    {
        title: 'Exams & Resources',
        summary: 'Connect your assigned reading and syllabi directly to upcoming exam schedules, powered by a unified library database.',
        points: [
            'Syllabus Integration: Connect assigned reading directly to specific exam dates.',
            'Semester-Wise: Your entire academic journey is cleanly divided into manageable terms.',
            'Integrated PYQ Library: Unified access to the college library\'s official exam database.',
        ],
    },
    {
        title: 'Matrix Protocol',
        summary: 'Absolute data privacy through decentralized, end-to-end encrypted official communication channels.',
        points: [
            'Decentralized Infrastructure: Absolute data privacy hosted on official college servers.',
            'End-to-End Encryption: Communications remain private, unlike fragmented WhatsApp groups.',
            'Official Channels: Direct lines to professors, TAs, and specific project groups.',
        ],
    },
];

export default function FeaturesPage() {
    const rootRef = useRef(null);
    useIcebergEntry(rootRef);

    return (
        <div className="split-page-wrapper split-page-wrapper--ice" ref={rootRef}>
            <div className="split-page-left">
                <div className="split-number">02</div>
            </div>
            <div className="split-page-middle">
                <h1 className="split-title">Core Features</h1>
                <p>
                    Nexu combines attendance, assignments, resources, and secure communication into one campus
                    operating system for students and faculty.
                </p>
                {CORE_FEATURES.map((feature, index) => (
                    <section key={feature.title} className="split-feature-block">
                        <h2>
                            <span className="split-feature-index">{index + 1}.</span> {feature.title}
                        </h2>
                        <p>{feature.summary}</p>
                        <ul className="feature-list">
                            {feature.points.map((point) => (
                                <li key={point}>{point}</li>
                            ))}
                        </ul>
                    </section>
                ))}
            </div>
            <div className="split-page-right split-page-right--features">
                <div className="right-top-text">Integrated Modules</div>
                <div className="right-bottom-text">Every feature is connected so context never gets lost across workflows.</div>
            </div>
        </div>
    );
}

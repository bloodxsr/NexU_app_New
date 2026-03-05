import React, { useState } from 'react';
import { Home, Monitor, Cog, Megaphone, Settings, CircleDashed } from 'lucide-react';
import './MatrixProtocol.css';
import { useAuth } from '../../context/useAuth';

export default function MatrixSidebar({ activeSpace, setActiveSpace }) {
    const { profile, user } = useAuth();
    const [showProfileMenu, setShowProfileMenu] = useState(false);

    const spaces = [
        { id: 'all', name: 'Home', icon: <Home size={22} /> },
        { id: 'cs', name: 'Computer Science', icon: <Monitor size={22} /> },
        { id: 'eng', name: 'Engineering', icon: <Cog size={22} /> },
        { id: 'announcements', name: 'Announcements', icon: <Megaphone size={22} /> }
    ];

    const handleSetStatus = () => {
        alert("Set status functionality will be connected via Matrix SDK");
        setShowProfileMenu(false);
    };

    const handleSettings = () => {
        alert("Settings modal will be implemented here");
        setShowProfileMenu(false);
    };

    return (
        <div className="matrix-sidebar">
            <div className="matrix-sidebar-spaces">
                {spaces.map(space => (
                    <button
                        key={space.id}
                        className={`matrix-space-btn ${activeSpace === space.id ? 'active' : ''}`}
                        onClick={() => setActiveSpace(space.id)}
                        title={space.name}
                    >
                        {space.icon}
                    </button>
                ))}
            </div>

            <div className="matrix-sidebar-footer">
                <div
                    className="matrix-user-avatar"
                    title={profile?.email || user?.email}
                    onClick={() => setShowProfileMenu(!showProfileMenu)}
                >
                    {(profile?.username || user?.email || '?').charAt(0).toUpperCase()}
                    <div className="matrix-status-indicator online"></div>
                </div>

                {showProfileMenu && (
                    <div className="matrix-profile-dropdown">
                        <div className="matrix-profile-header">
                            <strong>{profile?.username || 'User'}</strong>
                            <span>{profile?.email || user?.email}</span>
                        </div>
                        <div className="matrix-profile-actions">
                            <button onClick={handleSetStatus}>
                                <CircleDashed size={16} style={{ marginRight: '8px', verticalAlign: 'middle' }} /> Set Status
                            </button>
                            <button onClick={handleSettings}>
                                <Settings size={16} style={{ marginRight: '8px', verticalAlign: 'middle' }} /> Settings
                            </button>
                        </div>
                    </div>
                )}
            </div>
        </div>
    );
}

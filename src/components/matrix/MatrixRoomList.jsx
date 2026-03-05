import React from 'react';
import { Plus, Hash } from 'lucide-react';
import './MatrixProtocol.css';

export default function MatrixRoomList({ channels, activeChannelId, setActiveChannelId, isLoading }) {

    const handleCreateRoom = () => {
        const roomName = prompt("Enter new room name:");
        if (roomName) {
            alert(`Create Room API call for "${roomName}" will be connected via Matrix SDK`);
        }
    };

    return (
        <div className="matrix-room-list">
            <div className="matrix-room-list-header">
                <div className="matrix-room-list-title-row">
                    <h2>Channels</h2>
                    <button className="matrix-icon-btn" title="Create or Join Room" onClick={handleCreateRoom}>
                        <Plus size={20} />
                    </button>
                </div>
                <div className="matrix-search-bar">
                    <input type="text" placeholder="Filter rooms..." />
                </div>
            </div>

            <div className="matrix-rooms">
                {isLoading ? (
                    <div className="matrix-loading">Loading channels...</div>
                ) : channels.length === 0 ? (
                    <div className="matrix-empty-state">No channels available.</div>
                ) : (
                    channels.map(channel => (
                        <button
                            key={channel.id}
                            className={`matrix-room-btn ${activeChannelId === channel.id ? 'active' : ''}`}
                            onClick={() => setActiveChannelId(channel.id)}
                        >
                            <span className="room-icon"><Hash size={16} /></span>
                            <span className="room-name">{channel.name}</span>
                        </button>
                    ))
                )}
            </div>
        </div>
    );
}

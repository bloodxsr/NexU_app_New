import { useEffect, useState, useMemo } from 'react';
import { Navigate } from 'react-router-dom';
import { useAuth } from '../context/useAuth';
import { useMatrix } from '../context/MatrixContext';

import MatrixSidebar from '../components/matrix/MatrixSidebar';
import MatrixRoomList from '../components/matrix/MatrixRoomList';
import MatrixChatArea from '../components/matrix/MatrixChatArea';
import MatrixLogin from '../components/matrix/MatrixLogin';
import '../components/matrix/MatrixProtocol.css';

export default function MatrixProtocol() {
    const { user, loading: authLoading, profileError } = useAuth();
    const { client, login, register, syncError } = useMatrix();

    const [activeSpace, setActiveSpace] = useState('all');
    const [selectedChannelId, setSelectedChannelId] = useState('');
    const [draft, setDraft] = useState('');
    const [postError, setPostError] = useState('');

    const [rooms, setRooms] = useState([]);
    const [messages, setMessages] = useState([]);
    const [isLoadingMessages, setIsLoadingMessages] = useState(false);

    // Fetch Matrix Rooms
    useEffect(() => {
        if (!client) return;

        const updateRooms = () => {
            const matrixRooms = client.getVisibleRooms().map(r => ({
                id: r.roomId,
                name: r.name || 'Unnamed Room'
            }));
            setRooms(matrixRooms);

            if (!selectedChannelId && matrixRooms.length > 0) {
                setSelectedChannelId(matrixRooms[0].id);
            }
        };

        client.on('Room', updateRooms);
        // Initial load
        updateRooms();

        return () => {
            client.removeListener('Room', updateRooms);
        };
    }, [client, selectedChannelId]);

    // Fetch Messages for Selected Room
    useEffect(() => {
        if (!client || !selectedChannelId) return;
        setTimeout(() => setIsLoadingMessages(true), 0);

        const room = client.getRoom(selectedChannelId);
        if (room) {
            const timeline = room.getLiveTimeline().getEvents();
            const formattedMessages = timeline
                .filter(e => e.getType() === 'm.room.message')
                .map(e => ({
                    id: e.getId(),
                    sender_id: e.getSender(),
                    sender_email: e.getSender(),
                    body: e.getContent().body,
                    created_at: e.getDate(),
                }));
            setTimeout(() => setMessages(formattedMessages), 0);
        }
        setTimeout(() => setIsLoadingMessages(false), 0);

        // Listen for new messages
        const handleTimelineEvent = (event, roomEvent) => {
            if (roomEvent.roomId === selectedChannelId && event.getType() === 'm.room.message') {
                setMessages(prev => [...prev, {
                    id: event.getId(),
                    sender_id: event.getSender(),
                    sender_email: event.getSender(),
                    body: event.getContent().body,
                    created_at: event.getDate(),
                }]);
            }
        };

        client.on('Room.timeline', handleTimelineEvent);

        return () => {
            client.removeListener('Room.timeline', handleTimelineEvent);
        };
    }, [client, selectedChannelId]);

    const handleSendMessage = async () => {
        if (!draft.trim() || !client || !selectedChannelId) return;

        setPostError('');
        try {
            await client.sendTextMessage(selectedChannelId, draft.trim());
            setDraft('');
        } catch (err) {
            setPostError('Failed to send message: ' + err.message);
        }
    };

    const activeChannelName = useMemo(() => rooms.find((c) => c.id === selectedChannelId)?.name, [rooms, selectedChannelId]);

    if (authLoading) {
        return <div className="matrix-container"><div className="matrix-loading">Loading Protocol...</div></div>;
    }

    if (!user) {
        return <Navigate to="/login" />;
    }

    if (profileError) {
        return <div className="matrix-container"><div className="matrix-error-message">{profileError}</div></div>;
    }

    if (!client) {
        return (
            <div className="matrix-container">
                <MatrixLogin onLogin={login} onRegister={register} />
            </div>
        );
    }

    return (
        <div className="matrix-container">
            {syncError && <div className="matrix-error-message" style={{ position: 'absolute', top: 0, width: '100%', zIndex: 1000, background: '#fc8181', color: 'black' }}>{syncError.message}</div>}
            <MatrixSidebar
                activeSpace={activeSpace}
                setActiveSpace={setActiveSpace}
            />

            <MatrixRoomList
                channels={rooms}
                activeChannelId={selectedChannelId}
                setActiveChannelId={setSelectedChannelId}
                isLoading={false}
            />

            <MatrixChatArea
                channelName={activeChannelName}
                messages={messages}
                isLoading={isLoadingMessages}
                draft={draft}
                setDraft={setDraft}
                onSend={handleSendMessage}
                isSending={false}
                postError={postError}
                currentUserId={client.getUserId()}
            />
        </div>
    );
}

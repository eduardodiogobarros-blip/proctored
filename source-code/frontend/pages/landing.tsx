import { createRoute } from "@tanstack/react-router";
import { Center, Flex, Text, Heading, Spinner, Box, Button as ChakraButton, Modal, ModalOverlay, ModalContent, ModalHeader, ModalBody, ModalFooter, useDisclosure } from "@chakra-ui/react";
import { ReactNode, useEffect, useRef, useState } from "react";
import { Button, Spacer } from "@freecodecamp/ui";
import { ProtectedRoute } from "../components/protected-route";
import { Header } from "../components/header";
import { Flash } from "../components/flash";
import { getExams } from "../utils/fetch";
import { rootRoute } from "./root";
import { useQuery, type UseQueryResult } from "@tanstack/react-query";
import { ExamCard } from "../components/exam-card";
import { getErrorMessage } from "../utils/errors";
import { RepeatIcon } from "@chakra-ui/icons";
import { useExamRequirements } from "../components/use-exam-requirements";
import { CameraPreview } from "../components/camera-preview";

function LandingParent({ examsQuery, req, children }: { examsQuery: UseQueryResult; req: ReturnType<typeof useExamRequirements>; children: ReactNode }) {
  const { flashKind, flashMessage } = LandingRoute.useSearch();
  const { hasBrowserOpen, isCameraReady, detectedCameras, cameraError, scanForCameras, requestCameraPermission, streamRef, mediaStream } = req;
  const { isOpen, onOpen, onClose } = useDisclosure({ defaultIsOpen: true });
  const [isFeedValid, setIsFeedValid] = useState(false);
  const isCameraVerified = isCameraReady && isFeedValid;
  const modalVid = useRef<HTMLVideoElement | null>(null);
  const cardVid = useRef<HTMLVideoElement | null>(null);

  useEffect(() => {
    if (isOpen && modalVid.current && streamRef.current) {
      modalVid.current.srcObject = streamRef.current;
      modalVid.current.play().catch(() => {});
    }
  }, [isOpen, isCameraReady, mediaStream]);

  useEffect(() => {
    if (isCameraReady && cardVid.current && streamRef.current) {
      cardVid.current.srcObject = streamRef.current;
      cardVid.current.play().catch(() => {});
    }
  }, [isCameraReady, mediaStream]);

  return (
    <>
      <Flash {...{ flashKind, flashMessage }} />
      <Header />
      <Modal isOpen={isOpen} onClose={onClose} isCentered>
        <ModalOverlay />
        <ModalContent>
          <ModalHeader>Camera Permission & Preview</ModalHeader>
          <ModalBody>
            <Text mb={3}>Grant access to your webcam and verify the video feed below before continuing.</Text>
            {cameraError && <Text color="fcc.danger" fontSize="sm" mb={3}>{cameraError}</Text>}
            <Box bg="black" borderRadius="md" overflow="hidden" height="200px" display="flex" alignItems="center" justifyContent="center" position="relative">
              {!isCameraVerified && <Text color="gray.400" fontSize="sm" position="absolute">Camera off — click Grant Camera Permission</Text>}
              <CameraPreview stream={mediaStream} active={isCameraReady} onFrameValid={setIsFeedValid} />
            </Box>
          </ModalBody>
          <ModalFooter gap={3}>
            {!isCameraVerified ? (
              <ChakraButton colorScheme="blue" onClick={async () => { const s = await requestCameraPermission(); if (s && modalVid.current) { modalVid.current.srcObject = s; modalVid.current.play().catch(() => {}); } }}>
                Grant Camera Permission
              </ChakraButton>
            ) : (
              <ChakraButton colorScheme="green" isDisabled={!isFeedValid} onClick={onClose}>{isFeedValid ? "Confirm Camera & Continue" : "Waiting for Live Video..."}</ChakraButton>
            )}
            <ChakraButton variant="ghost" onClick={onClose}>Close</ChakraButton>
          </ModalFooter>
        </ModalContent>
      </Modal>
      <Center as="main" id="main-content">
        <Flex flexDirection="column" maxWidth="700px" width="90%">
          <Spacer size="m" />
          <Flex justifyContent="space-between">
            <Heading as="h1" marginBottom={0}>Exam Selection</Heading>
            <Button size="medium" aria-label="Refresh exam list" disabled={examsQuery.isFetching} onClick={() => examsQuery.refetch()}><RepeatIcon /></Button>
          </Flex>
          <Spacer size="s" />
          <Box p={4} borderWidth="1px" borderRadius="md" borderColor="fcc.border">
            <Heading as="h2" size="sm" mb={2}>Security Requirements</Heading>
            <Text color={!hasBrowserOpen ? "green.400" : "fcc.danger"}>{!hasBrowserOpen ? "✓ No web browsers open" : "✗ Close all web browsers to unlock the exam"}</Text>
            <Flex alignItems="center" justifyContent="space-between" mt={2}>
              <Box>
                <Text color={isCameraVerified ? "green.400" : "fcc.danger"}>{isCameraVerified ? "✓ Camera active and permitted" : isCameraReady ? "✗ Camera feed is black or inactive — check your camera" : `✗ Camera access required (${detectedCameras.length} camera(s) detected)`}</Text>
                {cameraError && <Text fontSize="xs" color="fcc.danger">{cameraError}</Text>}
              </Box>
              <Flex gap={2}>
                <ChakraButton size="xs" variant="outline" onClick={scanForCameras}>Scan Camera</ChakraButton>
                <ChakraButton size="xs" colorScheme={isCameraReady ? "gray" : "blue"} onClick={onOpen}>{isCameraReady ? "Preview Camera" : "Enable Camera"}</ChakraButton>
              </Flex>
            </Flex>
            {isCameraReady && (
              <Box mt={3} bg="black" borderRadius="md" overflow="hidden" width="240px" height="135px" borderWidth="1px" borderColor="green.400">
                <CameraPreview stream={mediaStream} active={isCameraReady} onFrameValid={setIsFeedValid} />
              </Box>
            )}
          </Box>
          <Spacer size="m" />
          <Text>Please select the exam you would like to take from the list below.</Text>
          {children}
        </Flex>
      </Center>
    </>
  );
}

export function Landing() {
  const req = useExamRequirements();
  const examsQuery = useQuery({ queryKey: ["exams"], queryFn: getExams, retry: false, refetchOnWindowFocus: false });
  if (examsQuery.isPending || examsQuery.isFetching) return <LandingParent examsQuery={examsQuery} req={req}><Spinner alignSelf="center" size="xl" /></LandingParent>;
  if (examsQuery.isError) return <LandingParent examsQuery={examsQuery} req={req}><Text color="fcc.danger">{getErrorMessage(examsQuery.error)}</Text></LandingParent>;
  return (
    <LandingParent examsQuery={examsQuery} req={req}>
      <Box opacity={req.allRequirementsMet ? 1 : 0.45} pointerEvents={req.allRequirementsMet ? "auto" : "none"}>
        <ul style={{ listStyleType: "none", padding: 0 }}>{examsQuery.data.map((exam) => <ExamCard key={exam.id} exam={exam} />)}</ul>
      </Box>
    </LandingParent>
  );
}

export const LandingRoute = createRoute({ getParentRoute: () => rootRoute, path: "/landing", component: () => <ProtectedRoute><Landing /></ProtectedRoute> });
